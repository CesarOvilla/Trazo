#!/bin/sh
# Compila en release en la PC, arma el instalador y lo trae a dist/.
set -e
. "$(dirname "$0")/comun.sh"
cd "$(dirname "$0")"
V="$(sed -n 's/^version = "\(.*\)"/\1/p' ../../Cargo.toml | head -1)"
./sincronizar.sh | tail -1
./cargo.sh build --release -p trazo -p trazo-input --bins --example sonda --example pluma
./ps.sh <<PS
Set-Location "\$env:USERPROFILE\\trazo"
\$i = "\$env:LOCALAPPDATA\\Programs\\Inno Setup 6\\ISCC.exe"
if (-not (Test-Path \$i)) { "Falta Inno Setup: winget install JRSoftware.InnoSetup --scope user"; exit 1 }
& \$i /Q "/DVersion=$V" instalador\\trazo.iss
"ISCC salio con \$LASTEXITCODE"
PS
mkdir -p ../../dist
scp -q -o BatchMode=yes -o IdentitiesOnly=yes -i "$TRAZO_WIN_LLAVE" "${TRAZO_WIN}:trazo/dist/Instalar-Trazo-$V.exe" ../../dist/
ls -la ../../dist
