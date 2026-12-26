# Compilar y probar en la PC con Windows

Se trabaja en la Mac y se compila y prueba en una PC con Windows 11 por SSH. La PC necesita
OpenSSH, Rust (`x86_64-pc-windows-msvc`), los Build Tools de C++ y una sesión de escritorio
iniciada y sin bloquear con la misma cuenta.

Configuración, en `~/.config/trazo/windows.env` o como variables de entorno:

```sh
TRAZO_WIN=usuario@direccion
TRAZO_WIN_LLAVE=~/.ssh/mi_llave    # opcional
```

| Guion | Qué hace |
|---|---|
| `sincronizar.sh` | Copia lo que cambió (sin `target`) a `%USERPROFILE%\trazo` y borra allí lo que ya no existe |
| `cargo.sh <args>` | Ejecuta `cargo` en ese proyecto |
| `app.sh <segundos> <programa> [args]` | Lanza un programa en el escritorio de la PC e imprime su salida |
| `captura.sh <destino.png> [proceso]` | Trae una captura del escritorio, o de la ventana de un proceso |
| `ps.sh` | Ejecuta el PowerShell que llega por la entrada estándar |

```sh
cd herramientas/windows
./sincronizar.sh && ./cargo.sh build -p trazo && ./app.sh 60 'target\debug\trazo.exe'
```

Los auxiliares quedan en `%USERPROFILE%\trazo-herramientas`. `app.sh` y `captura.sh` crean las
tareas programadas `TrazoApp` y `TrazoCaptura` y las borran al terminar. Si la PC arrancó sin
monitor, el escritorio puede ser de solo 640 × 480.

## Prueba de la pluma

```sh
./cargo.sh build -p trazo-input --examples
./app.sh 60 'target\debug\examples\sonda.exe' ink      # pluma sintética de Windows
./app.sh 60 'target\debug\examples\sonda.exe' wintab   # wintab32.dll de mentira
```

Con la tableta real, en la PC que la tenga: `sonda.exe libre` desde una consola, dibujar, pulsar
el botón y cerrar la ventana. Hacerlo dos veces, con «Enable Windows Ink» marcado y sin marcar
en el driver de Huion. El resumen debe decir `Ink` y `Wintab` respectivamente, y muchos niveles
de presión distintos.

En la PC de pruebas (Radeon integrada, sin monitor) una ventana wgpu sobre Vulkan, y también la
elección por omisión, sale en blanco en las capturas; con DirectX 12 se ve bien. Para capturar:
`TRAZO_VARIABLES='WGPU_BACKEND=dx12' ./app.sh …`.
