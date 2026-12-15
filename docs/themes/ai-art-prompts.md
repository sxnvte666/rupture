# AI art prompts for Mako themes

Ready prompts for theme pictures. They work in any image generator (Midjourney, Flux, SDXL, Imagen, ...). Use art you made yourself or that your generator's licence lets you publish.

## Rules for all theme art

- Keep it TikTok-level: no nudity, nothing sexual or suggestive. Romance and kissing are fine.
- Characters are clearly adult (about 20 to 30), in normal, dry, everyday clothes. No wet or see-through clothes, no suggestive poses, no fan service camera angles.
- No sexualised minors and no youthful-looking characters in suggestive framing, ever.
- No real people, no logos, no text, no copyrighted characters.

## Formats

| Use | Size | Format | Theme field |
| --- | --- | --- | --- |
| Background | 1920x1080 or 2560x1440 (16:9), under 8 MB | PNG, JPEG or WebP | `launcher.background` (`kind: image`) |
| Side art (character) | about 1200x1800 (2:3), transparent, under 8 MB | PNG or WebP | `launcher.art` |
| Logo | 512x512, transparent | PNG | `launcher.logo` |

Backgrounds: keep the middle calm and darker, the launcher puts text and buttons there. Side art: the character stands at the left or right edge, full or three-quarter body, on a transparent background (generate on a plain flat colour and cut it out, or use a generator with transparent output).

## Default negative prompt

Add this to every prompt (or the generator's "negative" field):

```
nsfw, nudity, cleavage, revealing clothes, swimsuit, lingerie, wet clothes, see-through, suggestive pose, fan service, child, loli, young looking, text, watermark, logo, signature, extra fingers, deformed hands, blurry, low quality
```

## Backgrounds (16:9)

**1. Cozy cat café** — palette cream `#f7f2ec`, brown `#6b4a35`, pink `#f2a9a6`
```
Cozy Japanese-style cat café interior, warm morning light through large windows, wooden tables, potted plants, a few cats sleeping on cushions, steam rising from cups, soft pastel anime background art, painterly, calm empty centre, no people, 16:9
```

**2. Sakura garden** — pink `#f4b6c8`, green `#7aa874`, sky `#dff1fb`
```
Quiet Japanese garden in full cherry blossom bloom, stone path and small wooden bridge over a pond, petals drifting in the air, soft spring sky, anime background painting, gentle depth of field, open space in the middle, no people, 16:9
```

**3. Rainy city at night** — navy `#141a2e`, neon pink `#ff5fa2`, cyan `#4fd8ff`
```
Rainy city street at night, glowing shop signs without readable text, wet asphalt reflecting neon light, warm lit windows, a lone umbrella-shaped lamp post, lo-fi anime background art, moody but peaceful, dark calm centre, no people, 16:9
```

**4. Snowy cabin** — snow `#eef4fa`, wood `#8a5a3b`, window glow `#ffc46b`
```
Small wooden cabin in a snowy pine forest at dusk, warm yellow light in the windows, smoke from the chimney, soft falling snow, blue evening sky, cozy winter anime background painting, 16:9
```

**5. Ocean and lilies** — teal `#2a8fa0`, white `#f6fbff`, lily pink `#f7c5d5`
```
Calm turquoise ocean lagoon with floating water lilies near the shore, sunlight sparkling on the water, distant green island, clear sky, serene painterly illustration, bright and airy, empty centre, no people, 16:9
```

**6. Starry night hill** — indigo `#0f1230`, star `#fff4c2`, violet `#7b6cf6`
```
Grassy hill under a huge starry night sky with a faint milky way, a few fireflies, a lone tree silhouette, deep indigo and violet colours, dreamy anime background art, quiet and peaceful, 16:9
```

**7. Autumn shrine path** — orange `#d9772b`, red `#b3321f`, gold `#f2c46b`
```
Stone path leading to a small Japanese shrine, tunnel of red maple leaves, falling leaves, late afternoon golden light, calm atmosphere, detailed anime background painting, open centre, no people, 16:9
```

**8. Minimal gradient mood** — pick two colours from your palette
```
Abstract soft gradient background with subtle grain, smooth flowing shapes, very minimal, no objects, no text, wide 16:9, colours: <colour A> to <colour B>
```

## Character art (transparent PNG, 2:3)

Generate on a flat plain background, then remove it. Place on `launcher.art` with `side: left` or `right`.

**9. Catgirl barista** — cream, brown, pink
```
Full body anime illustration of an adult woman in her mid twenties with cat ears and a tail, wearing a cream blouse, brown apron and long dark skirt, holding a tray with a cup of tea, friendly smile, standing, side-lit, clean line art, plain flat light background, character sheet style, vertical 2:3
```

**10. Sakura kimono** — pink, white, green
```
Full body anime illustration of an adult woman in her mid twenties in a fully covering pink floral kimono with a green obi, holding a paper umbrella, long dark hair with a small flower pin, calm smile, standing, clean line art, plain flat background, vertical 2:3
```

**11. Rainy-night hoodie** — navy, neon pink
```
Full body anime illustration of an adult man or woman in their late twenties wearing a dark hooded jacket, jeans and sneakers, holding a transparent umbrella, relaxed pose, dry clothes, subtle neon rim light in pink and cyan, clean line art, plain flat background, vertical 2:3
```

**12. Winter scarf walker** — white, wood brown, warm orange
```
Full body anime illustration of an adult woman in her mid twenties in a thick knitted scarf, long wool coat, boots and mittens, holding a steaming mug, gentle smile, standing, soft warm light, clean line art, plain flat background, vertical 2:3
```

**13. Ocean sunhat traveller** — teal, white, lily pink
```
Full body anime illustration of an adult woman in her mid twenties in a white summer dress to the knee and a wide straw hat, holding a small lily bouquet, relaxed standing pose, bright airy colours, clean line art, plain flat background, vertical 2:3
```

**14. Knight with a cat** — steel grey, charcoal, gold
```
Full body illustration of an adult knight in light armour with a cape, a small cat sitting on the shoulder, calm confident stance, polished but friendly look, painterly anime style, plain flat background, vertical 2:3
```

**15. Cute mascot** (no humans) — any palette
```
Cute round mascot animal with big eyes (a small cat, fox or shark) holding a tiny sword, simple shapes, thick clean outline, sticker style, plain flat background, centred, square 1:1
```

## Workflow

1. Generate, pick the best, upscale if the generator gives less than 1920 px.
2. Backgrounds: check that text stays readable over the middle; raise `launcher.dim` (0 to 1) if not.
3. Side art: remove the background, trim the empty edges, export PNG or WebP with transparency.
4. Put the files in the theme bundle as `assets/<name>` (names: letters, digits, `.` `-` `_`) and name them in `theme.json`.
