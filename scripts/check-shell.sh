#!/usr/bin/env bash
set -euo pipefail

# Include extensionless launchers. Only the vendored launcher uses exceptions.
git ls-files -z | while IFS= read -r -d '' path; do
    [[ -f $path && ! -L $path ]] || continue
    case "$path" in
        skills/impeccable/scripts/impeccable)
            # Empty CDPATH, literal JS/help, literal newline and a trap callback.
            shellcheck -e SC1007,SC2016,SC2295,SC2329 -- "$path"
            ;;
        *.sh|*.bash|*.ksh|*.dash) shellcheck -- "$path" ;;
        *)
            if head -n 1 -- "$path" | grep -Eq '^#!.*[ /](ba|da|k)?sh([[:space:]]|$)'; then
                shellcheck -- "$path"
            fi
            ;;
    esac
done
