#!/usr/bin/env python3
"""Comprueba tipografías TTF para hmflow (solo fontTools).

Uso: python3 revisar.py <ttf>...

Por archivo imprime una línea con: familia, usWeightClass, si hay `tnum` en
GSUB, si las cifras 0-9 comparten avance y los caracteres que faltan de los
símbolos que usa la interfaz. Sale con 1 si falta alguno en cualquier archivo.
"""
import sys

from fontTools.ttLib import TTFont

SIMBOLOS = "αβγδεηλμνρστφψωΔ₀₁₂₃₄₅₆₇₈₉²³·°×−…«»"
CIFRAS = "0123456789"


def revisar(ruta):
    f = TTFont(ruta)
    familia = f["name"].getBestFamilyName()
    estilo = f["name"].getBestSubFamilyName()
    peso = f["OS/2"].usWeightClass
    gsub = f["GSUB"].table if "GSUB" in f else None
    tnum = bool(
        gsub
        and gsub.FeatureList
        and any(r.FeatureTag == "tnum" for r in gsub.FeatureList.FeatureRecord)
    )
    cmap = f.getBestCmap()
    hmtx = f["hmtx"]
    avances = [hmtx[cmap[ord(c)]][0] for c in CIFRAS if ord(c) in cmap]
    ancho_unico = len(avances) == len(CIFRAS) and len(set(avances)) == 1
    faltan = "".join(c for c in SIMBOLOS if ord(c) not in cmap)
    return {
        "familia": f"{familia} {estilo}",
        "peso": peso,
        "tnum": tnum,
        "ancho_unico": ancho_unico,
        "avances": sorted(set(avances)),
        "faltan": faltan,
    }


def main(rutas):
    if not rutas:
        print(__doc__)
        return 2
    codigo = 0
    for ruta in rutas:
        r = revisar(ruta)
        print(
            f"{r['familia']:<28} peso={r['peso']} "
            f"tnum={'sí' if r['tnum'] else 'no'} "
            f"cifras_ancho_unico={'sí' if r['ancho_unico'] else 'no'} "
            f"avances={r['avances']} "
            f"faltan={r['faltan'] or '-'}"
        )
        if r["faltan"]:
            codigo = 1
    return codigo


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
