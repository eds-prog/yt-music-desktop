# YT Music (escritorio)

Aplicación de escritorio para Windows que abre **music.youtube.com** en una ventana propia, ligera y sin anuncios.
Hecha en Rust con WebView2 (el motor de Edge que ya trae Windows).

> Proyecto no oficial. No está afiliado a Google ni a YouTube.

## Qué hace

- Las canciones empiezan tan rápido como en el navegador (es el reproductor web de YouTube Music).
- Bloquea los anuncios y los rastreadores conocidos.
- Gasta poca memoria: un solo proceso de renderizado y caché reducida al minimizar.
- **♪ Solo audio** (Ctrl+Shift+A): sin video, solo la canción.
- Selector de calidad de video (Auto hasta 1080p).
- **Mini reproductor** siempre visible (Ctrl+Shift+M o el botón ⧉).
- Teclas multimedia y el panel de Windows junto al volumen, con la carátula.
- Icono en la bandeja del sistema. Al cerrar, puedes ocultarla en la bandeja (sigue sonando en Solo audio) o salir.
- Recuerda el tamaño y la posición de la ventana.
- Se actualiza sola: busca versiones nuevas en este repositorio una vez al día y pregunta antes de instalar.

## Instalar

Descarga `YTMusic-Setup-<versión>.exe` desde [Releases](../../releases) y ábrelo.
No necesita permisos de administrador. Si Windows avisa de un "editor desconocido", elige **Más información → Ejecutar de todas formas** (el instalador no está firmado).

## Compilar

Necesitas Rust (MSVC) e [Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
cargo build --release                 # solo el programa
.\scripts\build-installer.ps1         # el instalador, en dist\
.\scripts\publish-release.ps1 -Notes "..."   # publica la versión de Cargo.toml en GitHub
```
