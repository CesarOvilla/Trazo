# Trazo — app de dibujo para Windows
Para alguien que empieza a dibujar en la PC, viene de ibisPaint y usa una Huion H420X (106×66 mm, sin botones en la tableta, presión 0-8191, sin inclinación). Prioridad: que sea obvia de usar y que el trazo se sienta bien. Nada de nombres, íconos ni pinceles copiados de ibisPaint.

## Crates
- `core`: documento, capas, mezcla, historial. **Solo lo cambia el coordinador.**
- `brush`: motor de pinceles. `tools`: bote, selección, transformar, filtros, figuras. `io`: archivos, galería, exportar. `input`: pluma en Windows. `app`: interfaz eframe (binario `trazo`).

## Reglas
- Cada agente edita solo su crate. Las firmas públicas ya definidas son un contrato: se pueden **añadir** cosas, no cambiar ni quitar. Si una firma está mal, dilo en el informe final.
- Píxeles RGBA8 premultiplicados; tiles `Arc` de 128 px. Trabaja por tiles y solo sobre la zona cambiada; `tile_mut` de un tile ausente lo crea, no lo hagas sin necesidad.
- Textos de interfaz, errores y comentarios en español con acentos. Identificadores en inglés. Comentarios solo donde el porqué no sea evidente.
- Dependencias nuevas: solo si ahorran trabajo real, con licencia permisiva (MIT/Apache/BSD/ISC/Zlib), que compilen para `x86_64-pc-windows-msvc`. Nada GPL.
- Sin `unwrap` en caminos que dependan de archivos o del sistema. Sin `todo!()` al terminar.
- Pruebas que comprueben comportamiento en `crates/<x>/tests`. Sin commits: los hace el coordinador.
- Compila con `CARGO_TARGET_DIR=target/ag-<crate>` y `-p <paquete>` para no bloquear a los demás. Quedan ~35 GB de disco y la Mac tiene 16 GB de RAM: usa `-j 4` y no compiles `--release` salvo para medir.
- Comandos lentos: divídelos en partes independientes y córrelas a la vez en una misma tanda; los guiones de medición, de un minuto como mucho. No te saltes pruebas por ahorrar tiempo.
- Versiones: `herramientas/publicar.sh` (firma y sube a GitHub; las copias instaladas se actualizan solas, `crates/app/src/update.rs`). No cambiar `PUBLIC_KEY`, `AppId` ni los nombres `Instalar-Trazo-X.Y.Z.exe` y `version.json`: dejaría sin actualizaciones a quien ya la tiene.
- El repositorio es público: nada de datos personales, direcciones ni claves.
- Temporales en el directorio scratchpad de la sesión, no en `/tmp` ni en el repo.
