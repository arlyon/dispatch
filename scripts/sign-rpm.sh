#!/usr/bin/env bash
set -euo pipefail
umask 077
export LC_ALL=C
: "${RPM_SIGNING_PRIVATE_KEY:?Missing RPM signing key}" "${RPM_SIGNING_PASSPHRASE:?Missing RPM signing passphrase}"
public_key=$1
shift
[[ $# == 1 && -f $1 && ! -L $1 && $1 == *.rpm ]] || { echo 'Expected one RPM' >&2; exit 1; }

export GNUPGHOME
GNUPGHOME=$(mktemp -d)
trap 'gpgconf --kill gpg-agent || true; rm -rf -- "$GNUPGHOME"' EXIT
printf '%s\n' "$RPM_SIGNING_PASSPHRASE" > "$GNUPGHOME/passphrase"
unset RPM_SIGNING_PASSPHRASE
# Only accept the key pinned by the checked-in public certificate.
fingerprint=$(gpg --batch --with-colons --show-keys "$public_key" | awk -F: '$1=="fpr" {print $10}')
[[ $fingerprint =~ ^[A-F0-9]{40}$ ]] || exit 1
if [[ $RPM_SIGNING_PRIVATE_KEY == '-----BEGIN PGP '* ]]; then
  printf '%s\n' "$RPM_SIGNING_PRIVATE_KEY"
else
  printf '%s' "$RPM_SIGNING_PRIVATE_KEY" | base64 --decode
fi | gpg --batch --import
unset RPM_SIGNING_PRIVATE_KEY
gpg --batch --list-secret-keys "$fingerprint" >/dev/null
rpmsign --define "_gpg_name $fingerprint" --define "__gpg $(command -v gpg)" \
  --define '_gpg_digest_algo sha256' \
  --define "_gpg_sign_cmd_extra_args --batch --pinentry-mode loopback --passphrase-file $GNUPGHOME/passphrase" \
  --addsign "$1"

# Some rpmkeys versions accept digest-only packages. Require a valid signature
# with no trusted keys other than the release certificate.
db="$GNUPGHOME/rpmdb"
mkdir "$db"
rpmkeys --dbpath "$db" --import "$public_key"
rpmkeys --dbpath "$db" --checksig --verbose "$1" | tee "$GNUPGHOME/verification"
grep -Eq 'Signature.*: OK$' "$GNUPGHOME/verification"
