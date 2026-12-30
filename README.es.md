[English](README.md)

<img src="assets/anotio.svg" width="96" alt="Icono de Anotio: barras de nivel verdes y azules">

# Anotio

Una aplicación pequeña de bandeja para macOS y Windows que graba una reunión y la envía a tu propio
servidor [Speakr](https://github.com/murtaza-nasir/speakr), que escribe la transcripción y las notas.

<img src="docs/images/bar-grabando.png" width="600" alt="Barra de grabación con el tiempo, los niveles de las dos voces y los botones para marcar un momento, pausar y terminar">

<img src="docs/images/home-audio.png" width="600" alt="Ajustes de audio con el micrófono, el audio del computador y un medidor de nivel para cada uno">

<img src="docs/images/save-marcas.png" width="360" alt="Ventana que aparece al terminar de grabar, con los momentos marcados, el título, las notas y el botón para guardar">

## Qué hace

- **Ctrl+Alt+R** (Control+Opción+R en un Mac) empieza a grabar. Las mismas teclas detienen la grabación.
  Puedes elegir otras teclas. También puedes grabar desde el menú de la bandeja.
- Graba tu micrófono y lo que suena en el computador en una sola pista, con un nivel parecido, así quedan
  los dos lados de una llamada. Cuando varias personas hablan al tiempo, la transcripción puede perder
  una parte.
- Una barra flotante muestra el tiempo y las dos voces. Desde ella puedes marcar un momento, pausar y
  terminar. Te avisa cuando no se oye uno de los lados durante 40 segundos.
- Al terminar, puedes cambiar el título y agregar notas. Los momentos marcados se agregan a las notas. Si
  no tocas la ventana en 30 segundos, o si la cierras, la grabación se guarda como está.
  **Descartar** la borra, después de preguntar.
- Una vez al día busca una versión nueva y te avisa, con un botón a la página de descarga. No descarga ni
  instala nada.
- Un aviso en la esquina sigue la subida. Sin conexión, las grabaciones esperan en este computador y se
  suben más tarde. Una grabación que Speakr rechaza se queda en el disco.
- **Abrir Anotio…** en el menú de la bandeja muestra la
  cuenta, los dispositivos de audio, el atajo y la barra, el idioma de la transcripción y qué pasa con el
  audio después de subirlo: se borra (por defecto), se guarda una semana o se guarda siempre. La semana se
  aplica a todas las copias que Anotio haya hecho, incluidas las anteriores.
- Solo corre un Anotio a la vez. Si lo abres otra vez, se muestra el que ya está en marcha.

## Estado

Versión temprana, 0.2.0.

- Se usa en macOS con Apple silicon.
- En Windows solo se ha probado con verificaciones automáticas. Nadie lo ha usado todavía en un PC real.
- Hay instaladores, pero no están firmados. Por eso, en macOS una versión nueva puede perder los permisos
  de audio sin ningún mensaje. Si el nivel de **Los demás** no se mueve, ejecuta este comando, abre la
  aplicación otra vez y acepta el aviso.

```bash
tccutil reset AudioCapture io.github.marioser.anotio
```

## Qué necesitas

- Un servidor [Speakr](https://github.com/murtaza-nasir/speakr), versión 0.12.8 o posterior, y una cuenta
  en él.
- macOS 14.6 o posterior, o Windows 10 u 11 con WebView2.
- Por ahora la interfaz está solo en español.

## Instalar

Descarga desde [Releases](https://github.com/marioser/anotio/releases):

| Tienes | Descarga |
|---|---|
| Un Mac, con procesador Apple o Intel | `Anotio-<versión>-macos-universal.dmg` |
| Windows, para una persona | `Anotio-<versión>-windows-x64-setup.exe` (no necesita permisos de administrador) |
| Windows, muchos PC de una red | `Anotio-<versión>-windows-x64.msi`, mira la [guía para administradores](packaging/README.md#for-administrators-deploying-on-a-network) (en inglés) |
| Windows, sin instalar | `Anotio-<versión>-windows-x64-portable.zip` (necesita WebView2 Runtime, incluido en Windows 11) |

En un Mac, mueve Anotio a Aplicaciones antes de activar el inicio automático, porque ese ajuste recuerda
dónde está la aplicación.

Los instaladores todavía no están firmados por Apple ni por Microsoft:

- **macOS**: al abrir Anotio por primera vez, el sistema dice que no puede verificarlo. Ve a Ajustes del
  Sistema > Privacidad y seguridad y pulsa «Abrir igualmente».
- **Windows**: SmartScreen muestra «Windows protegió su PC». Pulsa «Más información» y «Ejecutar de todas
  formas».

Cada versión trae un `SHA256SUMS.txt` para comprobar la descarga.

## Compilar desde el código

Necesitas [Rust](https://rustup.rs) (la versión estable actual).

```bash
git clone https://github.com/marioser/anotio.git
cd anotio
cargo test
./scripts/package-macos.sh           # macOS: dist/Anotio.app, necesita las Xcode Command Line Tools
pwsh packaging/windows/package.ps1   # Windows: instaladores y .zip en dist/
./scripts/package-windows.sh         # macOS o Linux: un .zip para Windows en dist/, necesita Docker
```

Lo que necesita el script de Windows está en
[packaging/README.md](packaging/README.md#testing-the-packages-locally). En el `.zip` hecho con Docker, deja
`WebView2Loader.dll` junto a `Anotio.exe`.

`Anotio --probe 10 test.mp3` graba 10 segundos sin interfaz y escribe lo que oyó en `test.txt`.
`Anotio --background` arranca solo con el icono de la bandeja, como cuando inicia con el equipo.

## Primer uso y permisos

Al abrir Anotio aparece la configuración: la dirección del servidor y después tu usuario y contraseña, o
un token de API creado en Speakr. Si tu servidor tiene desactivado el acceso con contraseña, usa un token.
Después puedes probar los dos niveles de audio.

La primera vez, macOS pide dos permisos: el micrófono y el audio del sistema.

Usa audífonos cuando puedas. Sin ellos, el micrófono también oye a las otras personas, una segunda vez.

## Privacidad

- El audio, con su título, fecha, notas e idioma, va solo al servidor que configuraste.
- Anotio no tiene telemetría. Una vez al día le pregunta a GitHub si hay una versión nueva. La consulta
  lleva solo el nombre y la versión de la aplicación, pero GitHub ve tu dirección de internet. Puedes
  desactivarlo con **Avisar cuando haya una versión nueva**, y las instalaciones administradas por tu
  empresa no preguntan.
- La dirección del servidor debe usar `https`. `http` sin cifrar solo se acepta para `localhost` y
  direcciones de redes privadas.
- Tu contraseña no se guarda. Se cambia por un acceso que solo puede subir grabaciones. Ese acceso, o tu
  token, se guarda en el Llavero de macOS o en el Administrador de credenciales de Windows.
- Cerrar sesión revoca el acceso creado con tu contraseña, si hay conexión. Un token pegado solo se
  olvida.
- Las grabaciones que esperan en este computador son archivos MP3 normales, sin cifrar.
- Avisa a los participantes que la reunión se está grabando y cumple la ley de tu país.

## Dónde quedan los archivos

| | macOS | Windows |
|---|---|---|
| Ajustes (`ajustes.json`), grabaciones pendientes (`grabaciones`) y copias guardadas (`copias`) | `~/Library/Application Support/Anotio` | `%LOCALAPPDATA%\Anotio` |
| Acceso a Speakr | Llavero | Administrador de credenciales |

## Contribuir

La ayuda es bienvenida, en español o en inglés. Mira [CONTRIBUTING.es.md](CONTRIBUTING.es.md).

## Licencia

El código propio de Anotio es [MIT](LICENSE). Las bibliotecas que usa conservan sus propios derechos de
autor y licencias, listados en [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) (en inglés).

Anotio enlaza el codificador MP3 LAME por medio de `mp3lame-encoder` y `mp3lame-sys`, que son crates
LGPL-3.0, y el código de LAME está bajo la GNU Library General Public License, versión 2 o posterior.
Quien distribuya una aplicación compilada debe conservar estos avisos y ofrecer el código fuente, para que
se pueda recompilar con un LAME modificado.

Speakr es un proyecto aparte, de sus propios autores y con su propia licencia. Anotio no está afiliado a
él.
