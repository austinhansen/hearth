# Third-party notices

Hearth is licensed under the GNU Affero General Public License v3.0 or later (see [LICENSE](LICENSE)). It includes or derives from the work below, which keeps its own license. The full license texts are in [LICENSES/](LICENSES/).

## Homarr

Hearth is a port of [Homarr](https://github.com/homarr-labs/homarr) from TypeScript to Rust.

Copyright (c) 2024 Meier Lukas, Thomas Camlong and Homarr Labs. Licensed under the Apache License, Version 2.0: [LICENSES/Apache-2.0-homarr.txt](LICENSES/Apache-2.0-homarr.txt).

Hearth's integrations and widgets follow Homarr's source: the integration and widget kinds and their options, secret kinds, the request and field mapping of the integrations, interface labels, and sample responses used in tests. `src/integrations/defs.rs` is generated from Homarr's `packages/definitions/src/integration.ts`. All of it was rewritten in Rust and changed to fit Hearth, which has its own server, storage, pages and design; none of Homarr's files are included as they are.

## Gridstack.js

`static/vendor/gridstack.js` and `static/vendor/gridstack.css`, version 12.3.3, from [gridstackjs.com](https://gridstackjs.com).

Copyright (c) 2019-2026 Alain Dumesny. v0.4.0 and older (c) 2014-2018 Pavel Reznikov, Dylan Weiss. Licensed under the MIT License: [LICENSES/MIT-gridstack.txt](LICENSES/MIT-gridstack.txt).

## Fonts

`static/vendor/*.woff2`: Inter, Bricolage Grotesque, Outfit, Manrope, Geist, Fraunces, Newsreader, Literata and Instrument Serif. Licensed under the SIL Open Font License, Version 1.1. Each font's copyright line and the license text are in [LICENSES/OFL-1.1-fonts.txt](LICENSES/OFL-1.1-fonts.txt).

## Wallpapers

The images in `static/wallpapers/` and where each comes from are listed in [static/wallpapers/credits.txt](static/wallpapers/credits.txt):

- Photographs from [Unsplash](https://unsplash.com), under the [Unsplash License](https://unsplash.com/license).
- Paintings by Monet, Hokusai, van Gogh and Seurat, in the public domain, from Wikimedia Commons.
- Five theme wallpapers from [Omarchy](https://github.com/omacom/omarchy-themes-backgrounds). Copyright (c) David Heinemeier Hansson. Licensed under the MIT License: [LICENSES/MIT-omarchy.txt](LICENSES/MIT-omarchy.txt).

## Not included

App icons come from [Dashboard Icons](https://github.com/homarr-labs/dashboard-icons) (Apache License 2.0). They are loaded from jsDelivr in the browser and are not part of this repository. The Rust crates Hearth depends on are downloaded at build time; each carries its own license.
