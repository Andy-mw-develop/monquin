"""Genera el icono y el logo de MONQUIN.

Sin argumentos crea el logo genérico de ejemplo que trae el programa
(crates/desktop/ui/). Para poner la marca de tu negocio sin tocar el código:

    python marca/generar_logo.py --subtitulo "FERRETERÍA PÉREZ" --destino "C:\\ProgramData\\MONQUIN\\marca"

o copia allí tus propios icono.png (cuadrado, 256 px), logo.png (horizontal,
unos 120 px de alto, fondo transparente) e icono.ico. El programa de escritorio
y la web los usan en lugar de los genéricos.

Necesita Pillow (pip install pillow).
"""

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

AZUL = (29, 42, 74, 255)
ROJO = (200, 16, 46, 255)
BLANCO = (255, 255, 255, 255)
GRIS = (138, 145, 168, 255)

RAIZ = Path(__file__).resolve().parent.parent
UI = RAIZ / "crates" / "desktop" / "ui"
FUENTES = [Path(r"C:\Windows\Fonts\bahnschrift.ttf"), Path(r"C:\Windows\Fonts\segoeuib.ttf"), Path("DejaVuSans-Bold.ttf")]
ESCALA = 4  # se dibuja más grande y se reduce: bordes suaves


def fuente(tam: int, estilo: bytes = b"Bold Condensed") -> ImageFont.FreeTypeFont:
    for ruta in FUENTES:
        try:
            f = ImageFont.truetype(str(ruta), tam)
        except OSError:
            continue
        try:
            f.set_variation_by_name(estilo)
        except Exception:
            pass
        return f
    return ImageFont.load_default(tam)


def ticket(d: ImageDraw.ImageDraw, x0: float, y0: float, x1: float, y1: float, color, fondo) -> None:
    """Ticket de caja: papel con el borde inferior dentado y líneas de texto."""
    w = x1 - x0
    dientes = 5
    paso = w / dientes
    alto_diente = paso * 0.5
    puntos = [(x0, y0), (x1, y0), (x1, y1)]
    for i in range(dientes):
        xd = x1 - i * paso
        puntos += [(xd - paso / 2, y1 - alto_diente), (xd - paso, y1)]
    d.polygon(puntos, fill=color)
    grosor = w * 0.09
    for i, largo in enumerate((0.7, 0.5, 0.6)):
        y = y0 + w * 0.2 + i * w * 0.2
        d.rounded_rectangle([x0 + w * 0.15, y, x0 + w * (0.15 + largo), y + grosor], radius=grosor / 2, fill=fondo)


def icono(tam: int) -> Image.Image:
    S = tam * ESCALA
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, S - 1, S - 1], radius=S * 0.22, fill=AZUL)
    ticket(d, S * 0.27, S * 0.18, S * 0.73, S * 0.82, BLANCO, AZUL)
    return img.resize((tam, tam), Image.LANCZOS)


def logo_horizontal(alto: int, nombre: str, subtitulo: str, color_texto, color_sub) -> Image.Image:
    H = alto * ESCALA
    f_nombre = fuente(int(H * 0.62))
    f_sub = fuente(int(H * 0.19), b"SemiBold Condensed")
    medir = ImageDraw.Draw(Image.new("RGBA", (1, 1)))
    cn = medir.textbbox((0, 0), nombre, font=f_nombre)
    cs = medir.textbbox((0, 0), subtitulo, font=f_sub)
    hueco = int(H * 0.2)
    W = H + hueco + max(cn[2] - cn[0], cs[2] - cs[0]) + 4 * ESCALA
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, H - 1, H - 1], radius=H * 0.22, fill=ROJO)
    ticket(d, H * 0.27, H * 0.18, H * 0.73, H * 0.82, BLANCO, ROJO)

    x = H + hueco
    y_nombre = int(H * 0.04)
    d.text((x - cn[0], y_nombre - cn[1]), nombre, font=f_nombre, fill=color_texto)
    y_linea = y_nombre + (cn[3] - cn[1]) + int(H * 0.07)
    d.rectangle([x, y_linea, x + (cn[2] - cn[0]), y_linea + max(2, int(H * 0.025))], fill=ROJO)
    y_sub = y_linea + int(H * 0.08)
    d.text((x - cs[0], y_sub - cs[1]), subtitulo, font=f_sub, fill=color_sub)
    return img.resize((W // ESCALA, alto), Image.LANCZOS)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--nombre", default="MONQUIN")
    p.add_argument("--subtitulo", default="PUNTO DE VENTA")
    p.add_argument("--destino", type=Path, default=UI)
    a = p.parse_args()
    a.destino.mkdir(parents=True, exist_ok=True)

    tamanos = [16, 24, 32, 48, 64, 128, 256]
    imagenes = {t: icono(t) for t in tamanos}
    imagenes[256].save(a.destino / "icono.png")
    imagenes[256].save(
        a.destino / "icono.ico",
        sizes=[(t, t) for t in tamanos],
        append_images=[imagenes[t] for t in tamanos if t != 256],
    )
    logo_horizontal(120, a.nombre, a.subtitulo, BLANCO, GRIS).save(a.destino / "logo.png")
    print("Logo generado en", a.destino)


if __name__ == "__main__":
    main()
