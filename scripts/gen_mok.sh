#!/usr/bin/env bash
# Generate a fresh MOK keypair for signing the patched kernel module.
# Output: mok/MOK.key (private - DO NOT COMMIT), mok/MOK.crt, mok/MOK.der
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MOK_DIR="$PROJECT/mok"

if [ -e "$MOK_DIR/MOK.key" ] || [ -e "$MOK_DIR/MOK.crt" ]; then
  echo "mok/MOK.key or mok/MOK.crt already exists; refusing to overwrite." >&2
  exit 1
fi

mkdir -p "$MOK_DIR"
openssl req -new -x509 -newkey rsa:2048 -nodes \
  -keyout "$MOK_DIR/MOK.key" \
  -out "$MOK_DIR/MOK.crt" \
  -days 3650 \
  -subj "/CN=hp14s-batcare MOK/" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -addext "keyUsage=digitalSignature" \
  -addext "extendedKeyUsage=codeSigning"
openssl x509 -in "$MOK_DIR/MOK.crt" -outform DER -out "$MOK_DIR/MOK.der"
chmod 600 "$MOK_DIR/MOK.key"
chmod 644 "$MOK_DIR/MOK.crt" "$MOK_DIR/MOK.der"
echo "Generated MOK keypair in $MOK_DIR"
