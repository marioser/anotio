[English](CONTRIBUTING.md)

# Contribuir a Anotio

Los issues y los pull requests son bienvenidos, en español o en inglés.

## Lo que nos importa

- **Una grabación nunca se pierde.** Cerrar la ventana de guardar, de cualquier forma, conserva la
  grabación. Un cierre inesperado deja un MP3 que se puede reproducir y que se sube en el siguiente
  arranque. Solo **Descartar**, después de preguntar, la borra.
- **Sigue siendo pequeña.** Pocas dependencias, ningún framework en la página y ningún navegador incluido.
  La ventana es un solo archivo, `src/ui.html`, que muestra el WebView del sistema, y los iconos de la
  bandeja se dibujan en el código.
- **Todos los botones funcionan.** Si otra aplicación ya usa el atajo que eliges, Anotio lo dice y
  conserva el anterior. El menú de la bandeja graba aunque no haya atajo.
- **El audio es de la persona que graba.** Va a su servidor y no hay telemetría. Las redirecciones HTTP
  están desactivadas, así la contraseña y el token van solo a la dirección que escribió.
- **Palabras sencillas, que cualquiera entiende.** La aplicación dice "No se oye a los demás desde hace
  40 s", no un código de error de audio.

## Cómo ayudar

- **Probar la versión de Windows en un PC real.** Nadie lo ha hecho todavía. Es la ayuda más útil hoy.
- **Traducir la interfaz.** Los textos están en `src/ui.html`, en los archivos de Rust y, para los avisos
  de permisos de macOS, en `scripts/package-macos.sh`. Aún no hay un sistema de traducción, así que abre
  un issue antes.
- **Avisar de dispositivos que no graban.**

## Reportar un error

Incluye:

- Sistema y versión, versión o commit de Anotio y versión de Speakr.
- Los dispositivos de audio: micrófono, parlantes o audífonos.
- Los pasos, lo que esperabas y lo que pasó.
- El resultado de una prueba. Graba 10 segundos de los dispositivos predeterminados y escribe `test.txt`.

```bash
# macOS
/Applications/Anotio.app/Contents/MacOS/Anotio --probe 10 test.mp3
# Windows, en la carpeta de la aplicación. El archivo aparece después de unos 10 segundos.
.\Anotio.exe --probe 10 test.mp3
```

Adjunta `test.txt`, no `test.mp3`. **Nunca adjuntes audio de reuniones reales, tokens ni direcciones de
servidores.** Revisa también tus capturas de pantalla.

## Problemas de seguridad

No abras un issue público. Usa **Report a vulnerability** en la
[pestaña Security](https://github.com/marioser/anotio/security) para avisarnos en privado.

## Proponer un cambio

Para algo grande, o para cualquier dependencia nueva,
[abre un issue](https://github.com/marioser/anotio/issues) antes. Las correcciones pequeñas pueden ir
directo a un pull request.

## Preparar el entorno y comprobar

Necesitas [Rust](https://rustup.rs) (la versión estable actual) y, en macOS, las Xcode Command Line Tools.

```bash
cargo test                     # pruebas unitarias
cargo run                      # ejecutar desde la terminal
./scripts/package-macos.sh     # dist/Anotio.app
./scripts/package-windows.sh   # dist/Anotio-windows-x64.zip, necesita Docker en macOS o Linux
python3 -m unittest discover -s scripts   # la decisión de publicar versión
```

Cierra el Anotio instalado antes de ejecutar tu versión: solo corre uno a la vez, y los dos usan los mismos
ajustes y grabaciones. Para comprobar la grabación y los permisos en macOS, usa la aplicación empaquetada.

## Mapa del código

| Archivo | Qué hace |
|---|---|
| `src/main.rs` | Arranca la aplicación, corre el ciclo de eventos y el modo `--probe`. |
| `src/app.rs` | Responde a la bandeja, al atajo, a las ventanas y a las subidas. |
| `src/audio.rs` | Captura el micrófono y el audio del computador y escribe el MP3 mono. |
| `src/speakr.rs` | Las llamadas al servidor Speakr: iniciar sesión, revisar un token, cerrar sesión, subir. |
| `src/store.rs` | Ajustes, el acceso, grabaciones pendientes de subir y copias locales. |
| `src/upload.rs` | Sube en segundo plano y reintenta cada minuto. |
| `src/update.rs` | Busca una vez al día una versión nueva y avisa. |
| `src/window.rs` | Crea y ubica las ventanas. |
| `src/shortcut.rs` | El atajo de teclado global. |
| `src/icon.rs` | Dibuja los iconos de la bandeja. |
| `src/ui.html` | Todas las pantallas: inicio, configuración, guardar, barra y aviso. |
| `scripts/` | Empaquetado para macOS y construcción para Windows con Docker, la versión de cada publicación y la lista de licencias de terceros. |
| `packaging/` | Los instaladores de Windows, las notas de cada versión y la guía para publicar e instalar en red. |
| `.github/workflows/` | Las comprobaciones de cada pull request y las publicaciones. |
| `assets/` | Iconos. |

## Publicación de versiones

Los cambios se acumulan en `main`. Por defecto, cada 10 (un pull request fusionado o un commit directo es
uno) el flujo de publicación construye y publica una versión nueva. Un responsable también puede publicar
antes a mano, y la primera versión siempre se publica a mano. El número de versión sale de los Conventional
Commits desde la anterior, así que no lo subas tú. Los detalles están en
[packaging/README.md](packaging/README.md) (en inglés).

## Estilo

- Rust compacto. Sigue el código que rodea tu cambio.
- Código y comentarios en inglés. Los comentarios explican el porqué.
- Textos de la interfaz en español, con los acentos correctos.
- [Conventional Commits](https://www.conventionalcommits.org/), por ejemplo `fix: keep the notes`.
- La lógica nueva llega con una prueba.

## Lista para el pull request

- [ ] `cargo test` pasa.
- [ ] La lógica nueva tiene una prueba.
- [ ] Lo probé en la aplicación y dije en qué sistema.
- [ ] Actualicé el README o esta guía si cambió el comportamiento.
- [ ] Una dependencia nueva o actualizada tiene una licencia que permite distribuirla con una aplicación
      MIT, y ejecuté `python3 scripts/third-party-licenses.py`.

## Licencia de las contribuciones

Al contribuir aceptas que tu aporte se publica bajo la [licencia MIT](LICENSE).

## Trato amable

Supón buena fe. Los moderadores pueden retirar los abusos.
