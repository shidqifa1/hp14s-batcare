// hpbat - direct access to HP EC mailbox via ACPI IndexField ports 0x500/0x501
// Must be run as root (ioperm). Read-only by default; "write" subcommand writes.
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/io.h>
#include <unistd.h>

#define IDX_PORT 0x500
#define DAT_PORT 0x501

static int rd(unsigned char idx) {
    outb(idx, IDX_PORT);
    return inb(DAT_PORT);
}

static void wr(unsigned char idx, unsigned char val) {
    outb(idx, IDX_PORT);
    outb(val, DAT_PORT);
}

int main(int argc, char **argv) {
    if (ioperm(IDX_PORT, 2, 1) != 0) {
        fprintf(stderr, "ioperm failed: %s\n", strerror(errno));
        return 1;
    }
    if (argc < 2) {
        fprintf(stderr, "usage: %s read <idx> [idx...] | write <idx> <val> | rdwr <idx> <val>\n", argv[0]);
        return 2;
    }
    if (strcmp(argv[1], "read") == 0) {
        for (int i = 2; i < argc; i++) {
            unsigned long idx = strtoul(argv[i], NULL, 0);
            int v = rd((unsigned char)idx);
            printf("0x%02lX = 0x%02X (%d)\n", idx, v, v);
        }
        return 0;
    }
    if (strcmp(argv[1], "write") == 0 && argc == 4) {
        unsigned long idx = strtoul(argv[2], NULL, 0);
        unsigned long val = strtoul(argv[3], NULL, 0);
        printf("before: 0x%02lX = 0x%02X\n", idx, rd((unsigned char)idx));
        wr((unsigned char)idx, (unsigned char)val);
        usleep(100000);
        printf("after : 0x%02lX = 0x%02X\n", idx, rd((unsigned char)idx));
        return 0;
    }
    // Test sequence for SBCO semantics: write BATD (data) then BATC (command)
    if (strcmp(argv[1], "sbco") == 0 && argc == 4) {
        unsigned long arg0 = strtoul(argv[2], NULL, 0);
        unsigned long arg1 = strtoul(argv[3], NULL, 0);
        if (arg0 != 0) {
            fprintf(stderr, "only arg0=0 implemented\n");
            return 2;
        }
        unsigned char batd, batc;
        switch (arg1) {
            case 0: case 1: case 2: case 3: case 4: case 5:
                batd = (unsigned char)arg1; batc = 0x3A; break;
            case 6: batd = 0x55; batc = 0x3C; break;
            case 7: batd = 0x44; batc = 0x3C; break;
            default: fprintf(stderr, "mode 0..7 only\n"); return 2;
        }
        printf("before: BATC[0x82]=0x%02X BATD[0x84]=0x%02X\n", rd(0x82), rd(0x84));
        wr(0x84, batd);
        wr(0x82, batc);
        usleep(200000);
        printf("after : BATC[0x82]=0x%02X BATD[0x84]=0x%02X\n", rd(0x82), rd(0x84));
        return 0;
    }
    fprintf(stderr, "bad args\n");
    return 2;
}
