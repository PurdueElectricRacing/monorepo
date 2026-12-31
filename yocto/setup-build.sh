#!/usr/bin/env bash

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    printf '%s\n' 'From monorepo/yocto, run source ./setup-build.sh in Bash.' >&2
    exit 1
fi

if [[ ! -f layers/openembedded-core/oe-init-build-env || ! -x layers/bitbake/bin/bitbake ]]; then
    printf '%s\n' 'From monorepo/yocto, run git submodule update --init --recursive -- layers, then source ./setup-build.sh.' >&2
    return 1
fi

mkdir -p build || return 1
TEMPLATECONF="$PWD/meta-torque-vectoring/conf/templates/default" \
    source "$PWD/layers/openembedded-core/oe-init-build-env" build
