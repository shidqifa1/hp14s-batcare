#!/usr/bin/env python3
"""hp14s-batcare daemon.

Maintains the battery charge limit using the standard Linux
/sys/class/power_supply/BAT0/charge_behaviour interface exposed by the
patched hp-wmi module (HP WMI command 0x2B, ACPI SBCO/GBCO).

Hysteresis:
  capacity >= STOP_PERCENT   -> inhibit-charge
  capacity <= RESUME_PERCENT -> auto
  in between                 -> leave current behaviour unchanged
"""

from __future__ import annotations

import os
import re
import signal
import sys
import time
from pathlib import Path

CONFIG_PATH = Path(os.environ.get("HP14S_BATCARE_CONFIG", "/etc/hp14s-batcare.conf"))
FULL_ONCE_MARKER = Path("/run/hp14s-batcare/full-charge-once")
DEFAULTS = {
    "BATTERY": "BAT0",
    "AC_SUPPLY": "AC",
    "STOP_PERCENT": "80",
    "RESUME_PERCENT": "40",
    "POLL_SECONDS": "30",
}

BEHAVIOUR_AUTO = "auto"
BEHAVIOUR_INHIBIT = "inhibit-charge"
BEHAVIOUR_FORCE_DISCHARGE = "force-discharge"
VALID_BEHAVIOURS = {
    BEHAVIOUR_AUTO,
    BEHAVIOUR_INHIBIT,
    BEHAVIOUR_FORCE_DISCHARGE,
}

_stop_requested = False


def log(msg: str) -> None:
    print(time.strftime("%Y-%m-%d %H:%M:%S"), msg, flush=True)


def load_config() -> dict[str, str]:
    cfg = dict(DEFAULTS)
    if CONFIG_PATH.is_file():
        for raw in CONFIG_PATH.read_text(encoding="utf-8").splitlines():
            line = raw.split("#", 1)[0].strip()
            if not line or "=" not in line:
                continue
            key, value = line.split("=", 1)
            key = key.strip()
            value = value.strip().strip("\"'")
            if key in cfg:
                cfg[key] = value
    return cfg


def parse_bool(value: str) -> bool:
    return value.strip().lower() in {"1", "true", "yes", "on"}


def read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except OSError:
        return None


def read_int(path: Path) -> int | None:
    text = read_text(path)
    if text is None:
        return None
    try:
        return int(text.strip())
    except ValueError:
        return None


def parse_current_behaviour(text: str) -> str | None:
    """Parse sysfs charge_behaviour output like '[auto] inhibit-charge'."""
    match = re.search(r"\[([^\]]+)\]", text)
    if match:
        return match.group(1)
    parts = text.split()
    return parts[0] if len(parts) == 1 else None


def available_behaviours(text: str) -> set[str]:
    return set(re.findall(r"\[?([a-z-]+)\]?", text)) & VALID_BEHAVIOURS


def battery_paths(battery: str) -> tuple[Path, Path]:
    base = Path("/sys/class/power_supply") / battery
    return base / "capacity", base / "charge_behaviour"


def get_current_behaviour(path: Path) -> str | None:
    text = read_text(path)
    if text is None:
        return None
    return parse_current_behaviour(text)


def set_behaviour(path: Path, behaviour: str) -> bool:
    try:
        with path.open("w", encoding="utf-8") as fh:
            fh.write(behaviour + "\n")
    except OSError as exc:
        log(f"ERROR: cannot write '{behaviour}' to {path}: {exc}")
        return False
    actual = get_current_behaviour(path)
    if actual != behaviour:
        log(f"ERROR: wrote '{behaviour}' but read back '{actual}' from {path}")
        return False
    return True


def read_ac_online(ac_supply: str) -> bool | None:
    value = read_int(Path("/sys/class/power_supply") / ac_supply / "online")
    if value is None:
        return None
    return value == 1


def decide(
    capacity: int,
    current: str | None,
    ac_online: bool | None,
    stop: int,
    resume: int,
) -> str | None:
    if capacity >= stop:
        return BEHAVIOUR_INHIBIT
    if capacity <= resume:
        return BEHAVIOUR_AUTO
    # GBCO can report 0x02 (mapped to force-discharge) merely while running
    # on battery. Do not leave that mode active once AC is connected, or the
    # charger would be told to force-discharge instead of charging.
    if current == BEHAVIOUR_FORCE_DISCHARGE and ac_online is True:
        return BEHAVIOUR_AUTO
    return current


def handle_signal(signum: int, _frame: object) -> None:
    global _stop_requested
    _stop_requested = True
    log(f"received signal {signum}, exiting (current charge behaviour is left as-is)")


def main() -> int:
    signal.signal(signal.SIGTERM, handle_signal)
    signal.signal(signal.SIGINT, handle_signal)

    cfg = load_config()
    try:
        stop = int(cfg["STOP_PERCENT"])
        resume = int(cfg["RESUME_PERCENT"])
        poll = max(5, int(cfg["POLL_SECONDS"]))
    except ValueError:
        log("ERROR: STOP_PERCENT/RESUME_PERCENT/POLL_SECONDS must be integers")
        return 2
    if not (1 <= resume < stop <= 100):
        log(f"ERROR: need 1 <= RESUME_PERCENT ({resume}) < STOP_PERCENT ({stop}) <= 100")
        return 2

    battery = cfg["BATTERY"]
    ac_supply = cfg["AC_SUPPLY"]
    capacity_path, behaviour_path = battery_paths(battery)
    log(
        f"starting: battery={battery} ac={ac_supply} stop={stop}% resume={resume}% "
        f"poll={poll}s behaviour_path={behaviour_path}"
    )

    warned_missing = False
    warned_force_discharge = False
    prev_ac_online: bool | None = None
    last_inhibit_reassert = 0.0
    while not _stop_requested:
        capacity = read_int(capacity_path)
        if capacity is None or not behaviour_path.exists():
            if not warned_missing:
                log(
                    f"WARNING: battery interface missing "
                    f"(capacity={capacity_path.exists()}, charge_behaviour={behaviour_path.exists()})"
                )
                warned_missing = True
            sleep_with_signal(poll)
            continue
        warned_missing = False

        current = get_current_behaviour(behaviour_path)
        ac_online = read_ac_online(ac_supply)
        ac_changed = (
            prev_ac_online is not None
            and ac_online is not None
            and ac_online != prev_ac_online
        )
        full_once = FULL_ONCE_MARKER.exists()
        if full_once:
            # One-shot full charge requested from the web UI: charge to 100%,
            # then inhibit and fall back to the configured stop/resume limit.
            desired = (
                BEHAVIOUR_AUTO if capacity < 100 else BEHAVIOUR_INHIBIT
            )
        else:
            desired = decide(capacity, current, ac_online, stop, resume)

        force_write = False
        reason = ""
        if desired is not None and current != desired:
            force_write = True
        elif desired is not None and ac_changed and ac_online is True:
            # The EC may drop the charge-inhibit mode when the adapter is
            # removed; sysfs (hp-wmi cache) can still read inhibit-charge.
            # Re-send the mode to firmware whenever AC comes back online.
            force_write = True
            reason = " (AC online: reassert)"
        elif (
            desired == BEHAVIOUR_INHIBIT
            and ac_online is True
            and capacity >= stop
            and time.monotonic() - last_inhibit_reassert >= 300
        ):
            force_write = True
            reason = " (periodic reassert)"
        elif current == BEHAVIOUR_FORCE_DISCHARGE and not warned_force_discharge:
            log(
                f"WARNING: charge_behaviour is {BEHAVIOUR_FORCE_DISCHARGE} "
                f"(ac_online={ac_online}); leaving it while on battery / unknown AC state"
            )
            warned_force_discharge = True

        if force_write and desired is not None:
            log(
                f"capacity={capacity}% ac={ac_online} current={current} "
                f"-> setting {desired}{reason}"
            )
            if set_behaviour(behaviour_path, desired):
                if desired == BEHAVIOUR_INHIBIT:
                    last_inhibit_reassert = time.monotonic()
                warned_force_discharge = False
        elif current != BEHAVIOUR_FORCE_DISCHARGE:
            warned_force_discharge = False

        if full_once and capacity >= 100:
            try:
                FULL_ONCE_MARKER.unlink(missing_ok=True)
                log("full charge 100% reached; normal stop/resume limit restored")
            except OSError as exc:
                log(f"ERROR: cannot clear full-charge marker: {exc}")

        prev_ac_online = ac_online
        sleep_with_signal(poll)
    return 0


def sleep_with_signal(seconds: int) -> None:
    deadline = time.monotonic() + seconds
    while not _stop_requested and time.monotonic() < deadline:
        time.sleep(min(1.0, max(0.0, deadline - time.monotonic())))


if __name__ == "__main__":
    sys.exit(main())
