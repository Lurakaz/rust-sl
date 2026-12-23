#!/bin/bash
# Installs the original server, the v1.0.0 build and the tools on a clean Ubuntu box.
#   setup.sh <sl-server-v1.0.0-x86_64-unknown-linux-gnu.tar.gz>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
install=${SL_INSTALL:-/opt/sl-original}

export DEBIAN_FRONTEND=noninteractive
dpkg --add-architecture i386
apt-get update -q
apt-get install -y -q lib32gcc-s1 lib32stdc++6 libicu-dev curl ca-certificates python3 mono-mcs bpftrace

mkdir -p /opt/steamcmd /opt/rust-sl
curl -sSL https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz | tar xz -C /opt/steamcmd
# 15.0 is on the public-beta branch.
/opt/steamcmd/steamcmd.sh +force_install_dir "$install" +login anonymous \
    +app_update 996560 -beta public-beta validate +quit
tar xzf "$1" -C /opt/rust-sl

managed="$install/SCPSL_Data/Managed"
plugins="$HOME/.config/SCP Secret Laboratory/LabAPI/plugins/global"
mkdir -p "$plugins"
mcs -target:library -nostdlib -noconfig -out:"$plugins/FrameLog.dll" \
    -r:"$managed/mscorlib.dll" -r:"$managed/netstandard.dll" -r:"$managed/System.dll" \
    -r:"$managed/LabApi.dll" -r:"$managed/UnityEngine.CoreModule.dll" "$here/framelog/FrameLog.cs"
