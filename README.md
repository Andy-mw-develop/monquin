# MONQUIN · Punto de venta e inventario

Programa de punto de venta (TPV) e inventario para pequeños comercios, hecho en **Rust**.
Funciona en un PC con Windows y, en la misma red, desde cualquier celular con navegador.

> **Proyecto de ejemplo.** «MONQUIN» es solo el nombre del programa: el nombre del negocio, la moneda y el logo
> se cambian sin tocar el código (ver [Adaptarlo a tu negocio](#adaptarlo-a-tu-negocio)).

![Pantalla de venta](docs/capturas/venta.png)

<table>
  <tr>
    <td><img src="docs/capturas/informes.png" alt="Informes con gráfica de ventas"></td>
    <td><img src="docs/capturas/ticket.png" alt="Vista previa de un ticket"></td>
  </tr>
  <tr>
    <td align="center">Informes</td>
    <td align="center">Ticket</td>
  </tr>
</table>

**En el celular** (acceso, venta, inventario e informes):

![Versión para celulares](docs/capturas/movil.png)

<sub>Capturas con datos de ejemplo (`cargo run -p monquin-core --example sembrar_demo`, ver [Pruebas](#pruebas)).</sub>

| | |
|---|---|
| Lenguaje | Rust (workspace con 3 crates) |
| Escritorio | [Slint](https://slint.dev): interfaz nativa, ligera y en tema oscuro |
| Celulares | Web hecha en Rust con [axum](https://github.com/tokio-rs/axum) + [maud](https://maud.lambda.xyz): ~7 KB por página, sin frameworks de JavaScript |
| Base de datos | PostgreSQL con [sqlx](https://github.com/launchbadge/sqlx) y migraciones automáticas |
| Instalador | Inno Setup |

## Funciones

- **Venta:** escanea o escribe el código y pulsa Enter. **Cobrar** guarda el ticket y descuenta el stock en una sola transacción.
- **Inventario:** alta y edición de productos, entradas de mercancía y bajas.
- **Tickets:** historial con vendedor, vista previa, reimpresión y anulación (devuelve las unidades al stock).
- **Usuarios con PIN:** administradores y empleados. El PIN se guarda cifrado con Argon2. Tras 5 fallos hay que esperar 30 s.
  - Los **empleados** venden, imprimen y dan entrada de stock.
  - Los **administradores** además editan productos, anulan tickets, ven informes y gestionan usuarios y ajustes.
- **Recuperar el PIN de administrador** con un código de un solo uso (formato `XXXX-XXXX-XXXX-XXXX`).
- **Registro de quién hizo qué:** cada venta, anulación, movimiento de stock y **cambio de precio** queda asociado a su usuario.
- **Informes:** ventas por día, semana o mes con gráfica, más vendidos, productos sin ventas (dinero parado), ventas por vendedor y valor del inventario.
- **Exportar a Excel:** un `.xlsx` de 8 hojas con gráfica.
- **Impresora térmica ESC/POS:** por USB (RAW de Windows), por red (puerto 9100) o a archivo para probar sin impresora. Puede cortar el papel y abrir el cajón portamonedas.
- **Desde el celular:** las mismas funciones que en el escritorio, desde el navegador. No hace falta instalar ninguna app.

## Estructura

```
├── Cargo.toml              Workspace
├── .env.example            Plantilla de configuración para desarrollo
├── installer/              Instalador (Inno Setup) y script de compilación
├── marca/
│   └── generar_logo.py     Genera el logo genérico o el de tu negocio
└── crates/
    ├── core/               Lógica de negocio y base de datos (sin interfaz)
    │   ├── migrations/     Esquema SQL; se aplica solo al arrancar
    │   ├── tests/          Prueba de extremo a extremo contra PostgreSQL
    │   └── src/            productos, ventas, usuarios, informes, exportar (Excel),
    │                       impresion (texto del ticket), escpos, impresora, config…
    ├── desktop/            Programa de Windows (Slint)
    │   ├── ui/             Interfaz: app.slint, tema.slint (colores), paginas/…
    │   └── src/            Conecta cada botón con core
    └── web/                Servidor para celulares (axum + maud), también servicio de Windows
```

Los celulares nunca hablan con PostgreSQL: el servidor web corre en el PC y reutiliza `core`.
El dinero se guarda siempre en céntimos (enteros), nunca en decimales flotantes.

### Base de datos

| Tabla | Para qué |
|---|---|
| `productos` | Código o código de barras, nombre, precio, stock |
| `tickets`, `ticket_lineas` | Cada venta y sus productos (con copia del nombre y del precio) |
| `movimientos_stock` | Historial de cada entrada y salida de unidades, con su usuario |
| `usuarios` | Nombre, PIN cifrado y rol |
| `cambios_precio` | Precio anterior, precio nuevo, quién y cuándo |
| `recuperacion` | Código de recuperación de PIN (cifrado) |

## Puesta en marcha (desarrollo)

Requisitos: Windows 10/11, [Rust](https://rustup.rs) y [PostgreSQL](https://www.postgresql.org/download/) (probado con la 18).

```powershell
# 1. Crea un usuario y una base de datos en PostgreSQL
psql -U postgres -c "CREATE USER monquin WITH PASSWORD 'cambia-esto';"
psql -U postgres -c "CREATE DATABASE monquin OWNER monquin;"

# 2. Copia la plantilla y pon tu contraseña en DATABASE_URL
copy .env.example .env

# 3. Arranca
cargo run -p monquin-desktop      # programa de escritorio
cargo run -p monquin-web          # web para celulares: http://localhost:8090
```

Al abrirlo por primera vez se crean las tablas y se pide el **primer administrador** (nombre y PIN).
El programa de escritorio también tiene un asistente que crea la base de datos si le das la contraseña de `postgres`.

### Pruebas

```powershell
cargo test --workspace
```

La prueba de extremo a extremo (`crates/core/tests/flujo_ventas.rs`) necesita una base de datos **vacía** para pruebas
en `MONQUIN_TEST_DATABASE_URL`; sin ella se omite. ⚠️ Borra todos sus datos, así que nunca uses la base real.

Para probar el programa con datos de ejemplo (16 productos, 3 usuarios y 30 días de ventas) en esa misma base de pruebas:

```powershell
cargo run -p monquin-core --example sembrar_demo
```

Usuarios de ejemplo: **Laura** (administradora, PIN `1357`), **Carlos** (`2468`) y **Sofía** (`8642`).

## Adaptarlo a tu negocio

| Qué | Dónde |
|---|---|
| Nombre del negocio, moneda, ancho del ticket, impresora | **Ajustes** dentro del programa (se guarda en `C:\ProgramData\MONQUIN\config.env`) |
| Logo e icono | Copia `logo.png` (horizontal, fondo transparente, ~120 px de alto) e `icono.png` (cuadrado, 256 px) a `C:\ProgramData\MONQUIN\marca\`. Se usan en el escritorio y en la web en lugar de los genéricos. |
| Icono del `.exe` y del instalador | Pon tu `icono.ico` en `marca/propia/` (esa carpeta no se sube a git) y vuelve a compilar |
| Colores | `crates/desktop/ui/tema.slint` (escritorio) y la constante `CSS` de `crates/web/src/vista.rs` (web) |

También puedes generar un logo sencillo con tu nombre:

```powershell
pip install pillow
python marca/generar_logo.py --subtitulo "FERRETERÍA PÉREZ" --destino "C:\ProgramData\MONQUIN\marca"
```

## Celulares (`crates/web`)

```powershell
cargo build --release -p monquin-web
# Como administrador: lo instala como servicio de Windows (arranca con el PC) y abre el cortafuegos
target\release\monquin-web.exe --instalar-servicio
target\release\monquin-web.exe --desinstalar-servicio
```

En el celular, conectado al mismo WiFi, abre `http://IP-DEL-PC:8090` y usa «Añadir a pantalla de inicio».

- **Quién puede entrar:**
  - Desde la red local: todos los usuarios.
  - Desde [Tailscale](https://tailscale.com) (fuera de la tienda): **solo administradores**. Se comprueba en cada petición.
  - Desde internet: nadie. El servidor rechaza cualquier origen que no sea una red privada o Tailscale.
- **Sesión:** cookie aleatoria (`HttpOnly`, `SameSite=Strict`). Se cierra tras 8 h sin uso en la tienda o 30 min por Tailscale.
- **Cortafuegos:** el puerto solo se abre para redes *privadas* de Windows y para `100.64.0.0/10`. Si los celulares no conectan, marca el WiFi como red privada.
- **Configuración:** puerto en `MONQUIN_WEB_PUERTO`. Registro en `C:\ProgramData\MONQUIN\web.log`.

## Impresora térmica (ESC/POS)

En **Ajustes → Impresora de tickets**:

| Destino | Uso |
|---|---|
| Sin impresora (archivo de prueba) | Guarda cada ticket como `.bin` para probar sin impresora |
| Impresora de red (IP) | Conexión directa al puerto 9100 (o `IP:puerto`) |
| USB/Windows: *nombre* | Impresora instalada en Windows; se envía en modo RAW |

Opciones: tabla de caracteres (PC858 para Epson y compatibles, o Windows-1252), cortar el papel, abrir el cajón
e imprimir automáticamente al cobrar. Incluye botones de página de prueba y de abrir el cajón.

## Instalador

```powershell
powershell -ExecutionPolicy Bypass -File installer\compilar.ps1
```

Pasa las pruebas, compila en modo producción y deja `MONQUIN-Setup-x.y.z.exe` en `dist\`. Necesita [Inno Setup 6](https://jrsoftware.org/isinfo.php).
El instalador no incluye PostgreSQL: avisa si no lo encuentra. Por ahora instala solo el programa de escritorio; la web se instala con `--instalar-servicio`.

## Licencia

[MIT](LICENSE)
