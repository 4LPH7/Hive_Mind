# Third-party notices

## Model2Vec static embedding weights (cargo feature `semantic`)

Builds with `--features semantic` download one of these models at build time, verify a pinned
sha256, shrink it (f16, or int8 with a per-row scale) and compile it into the `hive` binary.
The weights are not stored in this repository.

| Model | Revision | Source |
|-------|----------|--------|
| potion-retrieval-32M | 6fc8051fab2a1e0ee76689cf08c853792ac285e7 | https://huggingface.co/minishlab/potion-retrieval-32M |
| potion-base-8M | bf8b056651a2c21b8d2565580b8569da283cab23 | https://huggingface.co/minishlab/potion-base-8M |

Both are published by MinishLab under the MIT License (model card `license: mit`). The copyright
line below is taken from the MinishLab model2vec project license
(https://github.com/MinishLab/model2vec/blob/main/LICENSE).

```
MIT License

Copyright (c) 2024 Thomas van Dongen

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The `model2vec-rs` crate (MIT) and the `tokenizers` crate (Apache-2.0) are linked only with
the `semantic` feature; their licenses ship with their sources on crates.io.

## Fonts of the website and the window

`docs/fonts/` holds a font under the SIL Open Font License 1.1, cut down to the characters the pages use. The full
license text lies beside it, and `hive.exe` carries it. Its window links to it under **Folders**.

- National Park: Copyright 2025 The National Park Project Authors (https://github.com/benhoepner/National-Park)

## Components in the website and the window

Parts of `docs/glass.js`, `docs/site.css`, `docs/index.html` and `src/ui/assets/` are adapted from
[React Bits](https://reactbits.dev) (Copyright (c) 2026 David Haz, MIT + Commons Clause) and
[Nexus UI](https://github.com/nexus-ui-labs/nexus-ui) (Copyright (c) 2026 Nexus UI Labs, MIT). These parts stay under their
own licenses, whatever the license of Hive says. [docs/licenses.txt](docs/licenses.txt) names them and holds both texts; it is
part of the website and of `hive.exe`.
