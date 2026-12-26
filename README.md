# Trazo

App de dibujo para Windows, pensada para tableta con pluma: sencilla de usar, sin cuentas ni pagos.

**[Descargar la última versión](https://github.com/CesarOvilla/Trazo/releases/latest)** (Windows 10 u 11 de 64 bits; se instala sin permisos de administrador).

- 25 pinceles con presión, estabilizador, reglas y simetría.
- Capas con 16 mezclas, recorte y transparencia fija.
- Vista previa del dibujo completo mientras se trabaja de cerca.
- Calcar una imagen: queda tenue y bloqueada, y no sale al exportar.
- Guardado automático; exporta PNG, JPEG, PSD y video del proceso.

El instalador no lleva certificado de Windows, así que puede salir un aviso la primera vez: «Más información» → «Ejecutar de todas formas».

## Actualizaciones

Al abrirse, Trazo consulta la última versión publicada aquí, la descarga en segundo plano y la instala al cerrar. También aparece el botón «Actualizar» en la galería. Solo acepta instaladores firmados con la clave del proyecto. Para desactivarlo: variable de entorno `TRAZO_SIN_ACTUALIZAR=1`.

## Desarrollo

Rust, con `eframe` y `wgpu`. En Windows: `cargo run --release -p trazo`. También abre en macOS para desarrollar, sin entrada de pluma.

- [AGENTS.md](AGENTS.md): cómo está dividido el código y sus reglas.
- [herramientas/windows](herramientas/windows/README.md): compilar y probar en una PC por SSH.
- `herramientas/publicar.sh`: sacar una versión.

Las fuentes incluidas (Nunito, Comic Neue y Patrick Hand) usan la licencia OFL.
