"""Dessine les pochettes imaginaires de la vidéo de présentation (numpy et Pillow)."""
import sys, os
import numpy as np
from PIL import Image, ImageFilter
from concurrent.futures import ProcessPoolExecutor

N = 640
Y, X = np.mgrid[0:N, 0:N] / N
def c(h): return np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)], float) / 255
def degrade(t, *cs):
    cs = [c(x) for x in cs]; t = np.clip(t, 0, 1) * (len(cs) - 1); i = np.minimum(t.astype(int), len(cs) - 2); f = (t - i)[..., None]
    a = np.array(cs); return a[i] * (1 - f) + a[i + 1] * f
def bruit(r, n, oct=5, p=0.5):
    x = np.linspace(0, 1, n); y = np.zeros(n)
    for k in range(oct):
        m = 3 * 2 ** k; v = r.uniform(-1, 1, m + 2); y += np.interp(x * m, np.arange(m + 2), v) * p ** k
    return y
def flou2(r, k):
    a = Image.fromarray((r.uniform(0, 1, (k, k)) * 255).astype('uint8')).resize((N, N), Image.BICUBIC); return np.asarray(a) / 255.
def mel(a, b, m): return a * (1 - m[..., None]) + b * m[..., None]
def bord(d, l=1.6): return np.clip(0.5 - d * N / l, 0, 1)

def montagnes(r, ciel, monts, astre=None):
    im = degrade(Y * 1.15, *ciel)
    if astre:
        col, x, y, t = astre; d = np.hypot(X - x, Y - y)
        im = np.clip(im + c(col) * (0.55 * np.exp(-(d / (t * 2.6)) ** 2))[..., None], 0, 1); im = mel(im, np.broadcast_to(c(col), im.shape), bord(d - t))
    n = len(monts)
    for k, m in enumerate(monts):
        h = 0.48 + 0.42 * k / n + bruit(r, N, 6, 0.52) * (0.13 - 0.05 * k / n)
        d = h[None, :] - Y
        brume = np.clip((Y - h[None, :]) * 2.2, 0, 1)[..., None] * 0.30
        coul = c(m) * (1 - brume) + c(ciel[-1]) * brume
        im = mel(im, coul, bord(d))
    return im
def mer(r, ciel, eau, astre, y0=0.58, t=0.17):
    im = degrade(Y / y0, *ciel); d = np.hypot(X - 0.5, Y - y0 + 0.08)
    im = np.clip(im + c(astre) * (0.4 * np.exp(-(d / 0.3) ** 2))[..., None], 0, 1); im = mel(im, np.broadcast_to(c(astre), im.shape), bord(d - t))
    e = degrade((Y - y0) / (1 - y0), *eau); prof = np.clip((Y - y0) / (1 - y0), 0, 1)
    ond = np.sin(Y ** 1.5 * 210 + np.interp(X, np.linspace(0, 1, N), bruit(r, N, 4)) * 3)
    large = t * (0.9 - 0.35 * prof) * (0.75 + 0.5 * flou2(r, 24))
    e = mel(e, np.broadcast_to(c(astre), e.shape), bord(np.abs(X - 0.5) - large, 6) * (ond > 0.1) * (0.85 - 0.6 * prof))
    return np.where((Y > y0)[..., None], e, im)
def nappes(r, *cs):
    im = np.broadcast_to(c(cs[0]), (N, N, 3)).copy(); u, v = X + (flou2(r, 5) - .5) * .5, Y + (flou2(r, 5) - .5) * .5
    for k in cs[1:]:
        x, y, s = r.uniform(0.05, .95), r.uniform(0.05, .95), r.uniform(.2, .36); im = mel(im, np.broadcast_to(c(k), im.shape), np.exp(-(((u - x) ** 2 + (v - y) ** 2) / s ** 2)))
    return im
def lignes(r, fond, trait):
    im = np.broadcast_to(c(fond), (N, N, 3)).copy(); x = np.linspace(0, 1, N)
    for k in range(34):
        b = 0.17 + k * 0.02; env = np.exp(-((x - .5 - r.uniform(-.05, .05)) / .15) ** 2)
        h = b - env * np.abs(bruit(r, N, 6, .6)) * 0.085; dedans = (x > .14) & (x < .86)
        d = h[None, :] - Y
        im = np.where(((d < 0) & (Y < b + .03) & dedans)[..., None], c(fond), im)
        pente = np.sqrt(1 + (np.gradient(h, x)) ** 2)[None, :]
        im = mel(im, np.broadcast_to(c(trait), im.shape), np.clip(1.4 - np.abs(d) * N / pente, 0, 1) * dedans)
    return im
def dunes(r, *cs):
    im = degrade(Y, cs[0], cs[1])
    for k, m in enumerate(cs[2:]):
        h = 0.36 + k * 0.155 + 0.07 * np.sin(X * r.uniform(2.5, 5) + r.uniform(0, 6)) + 0.02 * np.sin(X * 9 + k); d = h - Y
        im = mel(im, np.clip(c(m) * (1.18 - 1.5 * np.clip(-d, 0, .4))[..., None], 0, 1), bord(d))
    return im
def ville(r, ciel, mur, fen):
    im = degrade(Y, *ciel); d = np.hypot(X - .7, Y - .24); im = mel(im, np.broadcast_to(c('f6e8cf'), im.shape), bord(d - .075) * .95)
    for k in range(3):
        x = -0.02; coul = c(mur) * (1.9 - .55 * k)
        while x < 1:
            l, h = r.uniform(.07, .15), r.uniform(.42, .68) + k * .1
            m = (X >= x) & (X < x + l) & (Y > h); im[m] = coul
            if k:
                gx, gy = ((X - x) / .021), ((Y - h) / .031); on = (r.uniform(0, 1, (64, 64)) > .62)[np.clip(gy, 0, 63).astype(int), np.clip(gx, 0, 63).astype(int)]
                f = m & on & (gx % 1 > .35) & (gx % 1 < .85) & (gy % 1 > .35) & (gy % 1 < .8) & (X < x + l - .012); im[f] = c(fen) * r.uniform(.8, 1)
            x += l + r.uniform(0, .012)
    return im
def orbites(r, fond, *cs):
    im = degrade((X + Y) / 2, *fond)
    for k, m in enumerate(cs):
        t = .42 - k * .085; a = k * 1.3 + .5; cx, cy = .5 + .02 * k * np.cos(a), .5 + .02 * k * np.sin(a); d = np.hypot(X - cx, Y - cy)
        lum = (.72 + .5 * np.clip(((X - cx) * np.cos(a) + (Y - cy) * np.sin(a)) / t * .5 + .5, 0, 1))[..., None]; im = mel(im, np.clip(c(m) * lum, 0, 1), bord(d - t))
    return im
def pluie(r, *cs):
    im = nappes(r, *cs)
    for _ in range(300):
        x, y, t = r.uniform(0, 1), r.uniform(0, 1), r.uniform(.003, .013); i = (slice(max(0, int((y - t * 1.6) * N)), int((y + t * 1.6) * N) + 1), slice(max(0, int((x - t * 1.6) * N)), int((x + t * 1.6) * N) + 1))
        d = np.hypot(X[i] - x, (Y[i] - y) * .85); lum = np.clip(.5 + (Y[i] - y) / t * .5, 0, 1)
        im[i] = mel(im[i], np.clip(im[i] * .6 + lum[..., None] * .5, 0, 1), bord(d - t))
    return im

P = [
    lambda r: montagnes(r, ['0b1a33', '35507a', 'c98f7f'], ['5b5f80', '39415f', '1f2740', '0e1426'], ('ffe3c2', .66, .33, .07)),
    lambda r: mer(r, ['2a1748', '8a2f62', 'f0774f'], ['5b2354', '1b1033'], 'ffd08a'),
    lambda r: nappes(r, '101a3c', '3f6bff', 'c04dff', '14c7c0', '0b1030', 'ff7ab0'),
    lambda r: lignes(r, '0d0d10', 'f2efe8'),
    lambda r: ville(r, ['0c1230', '2d2f63', '9a5c7c'], '0b0d1c', 'ffcf7d'),
    lambda r: dunes(r, 'f6d7b0', 'f0a878', 'e58d5c', 'c9643f', '93402f', '5a2526'),
    lambda r: orbites(r, ['f3ead9', 'e6d3b6'], 'd9573f', 'f0a24a', 'f6d9a0', '2f4858'),
    lambda r: pluie(r, '16242b', '2f5d62', '7fa99b', 'e0a458', '0d171c', '4d7c8a'),
    lambda r: montagnes(r, ['dfeaf0', 'b8cfdc', 'f3f1ec'], ['a9bfcc', '7b98aa', '4c6b80', '28404f']),
    lambda r: mer(r, ['081224', '14304f', '3d6f8f'], ['1d4560', '071321'], 'eaf3f7', .62, .1),
    lambda r: nappes(r, 'f7c9b6', 'ff8f73', 'ffd98a', 'e96a8d', 'f9e6d8', 'c0579a'),
    lambda r: orbites(r, ['0f1226', '241a45'], '3b2d78', '7440a8', 'd65aa0', 'ffc58a'),
    lambda r: montagnes(r, ['10261f', '2f5a48', 'b9c48a'], ['5f8066', '3d6250', '21443a', '0f2721'], ('f7f0c4', .3, .3, .055)),
    lambda r: dunes(r, '101632', '3a3a72', '5a5296', '473f80', '2f2b60', '191a3d'),
    lambda r: lignes(r, 'e9573f', 'fff1dc'),
    lambda r: ville(r, ['1a0f2b', '5b2352', 'e0655c'], '140b1d', 'ffe0a0'),
    lambda r: nappes(r, '0c1f1c', '1f8a70', 'bedb39', '073b3a', '4fd1a5'),
    lambda r: mer(r, ['f4e3cf', 'f2c4a5', 'e79a86'], ['c9808a', '6d5277'], 'fff6e6', .6, .13),
    lambda r: pluie(r, '1a1430', '4a3b8f', 'c05299', 'f2a65a', '120d24', '6d83f2'),
    lambda r: orbites(r, ['dfe7e2', 'b9cbc4'], '274046', '4f8a8b', 'a3c9a8', 'f9ed69'),
]
def un(i):
    r = np.random.default_rng(40 + i); im = P[i](r)
    im = im * (1 - .22 * np.clip(np.hypot(X - .5, Y - .5) - .35, 0, 1))[..., None] + r.normal(0, .017, (N, N, 1))
    Image.fromarray((np.clip(im, 0, 1) * 255).astype('uint8')).save(os.path.join(sys.argv[1], f'c{i:02}.jpg'), quality=93)
if __name__ == '__main__':
    os.makedirs(sys.argv[1], exist_ok=True)
    with ProcessPoolExecutor(6) as e: list(e.map(un, range(len(P))))
    s = Image.new('RGB', (5 * 210, 4 * 210))
    for i in range(len(P)): s.paste(Image.open(os.path.join(sys.argv[1], f'c{i:02}.jpg')).resize((206, 206), Image.LANCZOS), (i % 5 * 210, i // 5 * 210))
    if len(sys.argv) > 2: s.save(sys.argv[2])
