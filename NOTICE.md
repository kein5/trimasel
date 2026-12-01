# Third-party notices

[日本語](#日本語)

TRIMASEL is distributed under the MIT License (see `LICENSE`). The Windows package also contains programs and data from other projects. Each keeps its own license; this file reproduces the notices their authors require. TRIMASEL's About / License screen shows the same text.

The license texts below were taken on 2026-12-01 from the upstream sources named in each section (Mozkey `v1.1.0` at `7f8af6b`, llama.cpp `v0.7.0` at `620d222`, and the crates.io packages listed in Section 2). This file records a reading of those texts; it is not legal advice.

**Release gate.** Lines marked `[PENDING: …]` name facts that are not confirmed yet. `scripts/assemble-beta-package.ps1` refuses to build a release package while any marker remains in this file.

## 1. What the package contains

| Path in the package | Component | Source | License |
|---|---|---|---|
| `trimasel.exe` | TRIMASEL | this repository | MIT (`LICENSE`) |
| `trimasel.exe` | Rust crates compiled into TRIMASEL | Section 2 | Apache-2.0, MIT |
| `conversion\mozc_server.exe` | Mozc conversion server with the Mozc open-source dictionary, built from TRIMASEL's Mozkey fork | Section 3 | BSD-3-Clause; dictionary under the IPAdic and ICOT terms and public domain |
| `conversion\mozc_zenz_scorer.exe` | Mozkey's Zenz scorer | Section 3 | BSD-3-Clause |
| `conversion\trimasel_mozc_launcher.exe` | Launcher that starts the conversion server | Section 3 | BSD-3-Clause |
| `conversion\llama-server.exe` | llama.cpp inference server, built from source | Section 4 | MIT, BSD-2-Clause, and public-domain parts |
| `conversion\msvcp140.dll`, `conversion\vcruntime140.dll`, `conversion\vcruntime140_1.dll` | Microsoft Visual C++ runtime | Section 5 | Microsoft redistributable files |
| `LICENSE`, `NOTICE.md` | License files | this repository | — |

Not in the package:

- The Zenz model. You can download it from TRIMASEL after agreeing to its terms (Section 6).
- Mozc's GUI tools and the Qt libraries they need. TRIMASEL does not build them.
- Mozkey's `daily` dictionary profile. TRIMASEL builds the open-source dictionary only.
- Japan Post postal-code data. Mozc's open-source dictionary does not include it.
- Fonts. TRIMASEL uses the fonts installed in Windows.

## 2. Rust crates in `trimasel.exe`

| Crate | Version | License | Use |
|---|---|---|---|
| `bytes` | 1.12.1 | MIT | compiled in |
| `prost` | 0.14.6 | Apache-2.0 | compiled in |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 (MIT chosen) | compiled in (Windows) |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 (MIT chosen) | compiled in (Windows) |
| `prost-derive` | 0.14.6 | Apache-2.0 | build only (code generator) |
| `anyhow` | 1.0.104 | MIT OR Apache-2.0 | build only |
| `either` | 1.19.0 | MIT OR Apache-2.0 | build only |
| `itertools` | 0.15.0 | MIT OR Apache-2.0 | build only |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 | build only |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | build only |
| `syn` | 2.0.119 | MIT OR Apache-2.0 | build only |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | build only |
| `serde` | 1.0.229 | MIT OR Apache-2.0 (MIT chosen) | compiled in (local protocol, M5) |
| `serde_core` | 1.0.229 | MIT OR Apache-2.0 (MIT chosen) | compiled in (local protocol, M5) |
| `serde_json` | 1.0.154 | MIT OR Apache-2.0 (MIT chosen) | compiled in (local protocol, M5) |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 (MIT chosen) | compiled in (local protocol, M5) |
| `memchr` | 2.8.3 | Unlicense OR MIT (MIT chosen) | compiled in (local protocol, M5) |
| `zmij` | 1.0.23 | MIT | compiled in (local protocol, M5) |
| `serde_derive` | 1.0.229 | MIT OR Apache-2.0 | build only |
| `syn` | 3.0.10 | MIT OR Apache-2.0 | build only (via `serde_derive`) |

Versions, release dates, and the 14-day check are recorded in `docs/m1-conversion-core.md` Section 5 and, for the M5 crates, `docs/m5-local-protocol.md` Section 7. "Build only" crates run while TRIMASEL is compiled and are not part of `trimasel.exe`; they are listed so that the list matches `Cargo.lock`. A unit test in `crates/trimasel-models` fails when a crate in `Cargo.lock` is missing from this table.

[PENDING: crates added by milestone M2 (for example the 2D canvas and text crates of D15) must be added to this table, with their notices, before a release package is built.]

### `prost`, `prost-derive`

Licensed under the Apache License, Version 2.0 (full text in Section 8.1). The crates ship no `NOTICE` file.

### `bytes`

```text
Copyright (c) 2018 Carl Lerche

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

### `windows-sys`, `windows-link`

```text
    MIT License

    Copyright (c) Microsoft Corporation.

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
    SOFTWARE
```

### `serde`, `serde_core`, `serde_json`, `itoa`, `zmij`

These crates ship this MIT license text without a copyright line:

```text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

### `memchr`

```text
The MIT License (MIT)

Copyright (c) 2015 Andrew Gallant

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

### `unicode-ident`

Its Unicode data is covered by the Unicode License v3 (full text in Section 8.2).

## 3. Conversion server (`conversion\`)

`mozc_server.exe`, `mozc_zenz_scorer.exe`, and `trimasel_mozc_launcher.exe` are built from source from branch `trimasel/v1.1.0` of https://github.com/kein5/mozkey. That branch starts at Mozkey `v1.1.0` (https://github.com/koyasi777/mozkey, commit `7f8af6b`), which is based on Mozc (https://github.com/google/mozc). TRIMASEL's changes on the branch (open-source dictionary only, separate pipe and profile names, and the launcher) are public there.

Includes code from Mozkey (https://github.com/koyasi777/mozkey), distributed under the same BSD-3-Clause terms as Mozc.

The launcher's own files carry the notice "Copyright 2026 TRIMASEL contributors. Distributed under the same BSD-3-Clause terms as Mozc."

### 3.1 Mozc and the Mozc open-source dictionary

The `LICENSE` file of Mozkey `v1.1.0`, identical to Mozc's. The dictionary notices (IPAdic by NAIST, ICOT, and the Okinawa dictionary) apply to the dictionary data compiled into `mozc_server.exe`.

```text
Copyright 2010-2018, Google Inc.
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
  * Redistributions in binary form must reproduce the above
    copyright notice, this list of conditions and the following disclaimer
    in the documentation and/or other materials provided with the
    distribution.
  * Neither the name of Google Inc. nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

---

Files: src/data/dictionary*

Copyright 2000, 2001, 2002, 2003 Nara Institute of Science
and Technology.  All Rights Reserved.

Use, reproduction, and distribution of this software is permitted.
Any copy of this software, whether in its original form or modified,
must include both the above copyright notice and the following
paragraphs.

Nara Institute of Science and Technology (NAIST),
the copyright holders, disclaims all warranties with regard to this
software, including all implied warranties of merchantability and
fitness, in no event shall NAIST be liable for
any special, indirect or consequential damages or any damages
whatsoever resulting from loss of use, data or profits, whether in an
action of contract, negligence or other tortuous action, arising out
of or in connection with the use or performance of this software.

A large portion of the dictionary entries
originate from ICOT Free Software.  The following conditions for ICOT
Free Software applies to the current dictionary as well.

Each User may also freely distribute the Program, whether in its
original form or modified, to any third party or parties, PROVIDED
that the provisions of Section 3 ("NO WARRANTY") will ALWAYS appear
on, or be attached to, the Program, which is distributed substantially
in the same form as set out herein and that such intended
distribution, if actually made, will neither violate or otherwise
contravene any of the laws and regulations of the countries having
jurisdiction over the User or the intended distribution itself.

NO WARRANTY

The program was produced on an experimental basis in the course of the
research and development conducted during the project and is provided
to users as so produced on an experimental basis.  Accordingly, the
program is provided without any warranty whatsoever, whether express,
implied, statutory or otherwise.  The term "warranty" used herein
includes, but is not limited to, any warranty of the quality,
performance, merchantability and fitness for a particular purpose of
the program and the nonexistence of any infringement or violation of
any right of any third party.

Each user of the program will agree and understand, and be deemed to
have agreed and understood, that there is no warranty whatsoever for
the program and, accordingly, the entire risk arising from or
otherwise connected with the program is assumed by the user.

Therefore, neither ICOT, the copyright holder, or any other
organization that participated in or was otherwise related to the
development of the program and their respective officials, directors,
officers and other employees shall be held liable for any and all
damages, including, without limitation, general, special, incidental
and consequential damages, arising out of or otherwise in connection
with the use or inability to use the program or any product, material
or result produced or otherwise obtained by using the program,
regardless of whether they have been advised of, or otherwise had
knowledge of, the possibility of such damages at any time during the
project or thereafter.  Each user will be deemed to have agreed to the
foregoing by his or her commencement of use of the program.  The term
"use" as used herein includes, but is not limited to, the use,
modification, copying and distribution of the program and the
production of secondary products from the program.

In the case where the program, whether in its original form or
modified, was distributed or delivered to or received by a user from
any person, organization or entity other than ICOT, unless it makes or
grants independently of ICOT any specific warranty to the user in
writing, such person, organization or entity, will also be exempted
from and not be held liable to the user for any such damages as noted
above as far as the program is concerned.

---

Files: src/data/dictionary*

Public Domain Dataです。使用・変更・配布に関しては一切の制限をつけません。
商品などに組み込むことも自由に行なってください。すでにいくつかの辞書には沖縄辞書が採用されています。
勝手ながら、沖縄辞書に寄贈された辞書も in the Public Domain' 扱いとさせていただきます。
```

### 3.2 Other components listed in Mozc's credits

Mozc's credits file (`src/data/installer/credits_en.html` in Mozkey `v1.1.0`) lists these components for the conversion server. Qt Base and the postal-code data in the same file are not part of TRIMASEL's build (Section 1).

[PENDING: confirm from the build graph of the fork (for example `bazel cquery 'deps(//server:mozc_server_win)'`) that exactly these components are linked into the three executables, including whether Protocol Buffers' `utf8_range` is linked; V2 left this open.]

#### Abseil - C++ Common Libraries

Version `20260107.1` (https://github.com/abseil/abseil-cpp). Licensed under the Apache License, Version 2.0 (full text in Section 8.1). Abseil ships no `NOTICE` file.

#### Protocol Buffers

Version `34.1` (https://github.com/protocolbuffers/protobuf).

```text
Copyright 2008, Google Inc.
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

    * Redistributions of source code must retain the above copyright
      notice, this list of conditions and the following disclaimer.
    * Redistributions in binary form must reproduce the above
      copyright notice, this list of conditions and the following disclaimer
      in the documentation and/or other materials provided with the
      distribution.
    * Neither the name of Google Inc. nor the names of its
      contributors may be used to endorse or promote products derived from
      this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Code generated by the Protocol Buffer compiler is owned by the owner
of the input file used when generating it.  This code is not
standalone and requires a support library to be linked with it.  This
support library is itself covered by the above license.
```

#### Japanese Usage Dictionary

```text
Copyright (c) 2011, Hiroyuki Komatsu, Shoji Ogura, Tsuyoshi Horo
All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are
permitted provided that the following conditions are met:

 * Redistributions of source code must retain the above
   copyright notice, this list of conditions and the
   following disclaimer.

 * Redistributions in binary form must reproduce the above
   copyright notice, this list of conditions and the
   following disclaimer in the documentation and/or other
   materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED
WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR
TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

#### Tamachi Phonetic Kanji Alphabet

```text
Each datum on this page is copyrighted by Tamachi phonetic kanji alphabet development team and is released under MIT License.

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

#### Windows Implementation Library

Version `1.0.230629.1` (https://github.com/microsoft/wil).

```text
    MIT License

    Copyright (c) Microsoft Corporation. All rights reserved.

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
    SOFTWARE
```

## 4. Inference server (`conversion\llama-server.exe`)

Built from source from llama.cpp `v0.7.0` (https://github.com/ggml-org/llama.cpp, commit `620d222`) with Mozkey's two patches, which fall under Section 3. `llama-server.exe` links the llama.cpp libraries and the vendored code below (from `tools/server`, `common`, `tools/mtmd`, and `vendor/` at that commit).

[PENDING: confirm the build options of the shipped `llama-server.exe`: whether web UI assets (`tools/ui`, npm packages with their own licenses) are embedded, and whether a TLS library (OpenSSL, BoringSSL, or LibreSSL) is linked. Either case adds notices to this section.]

### llama.cpp

```text
MIT License

Copyright (c) 2023-2026 The ggml authors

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

### cpp-httplib (`vendor/cpp-httplib`)

```text
The MIT License (MIT)

Copyright (c) 2017 yhirose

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

### JSON for Modern C++ (`vendor/nlohmann`)

```text
MIT License

Copyright (c) 2013-2025 Niels Lohmann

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

### xxHash (`vendor/hash/xxhash`)

```text
xxHash Library
Copyright (c) 2012-2021 Yann Collet
All rights reserved.

BSD 2-Clause License (https://www.opensource.org/licenses/bsd-license.php)

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice, this
  list of conditions and the following disclaimer in the documentation and/or
  other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

### rotate-bits (`vendor/hash/rotate-bits`)

```text
MIT License

Copyright (c) 2021 William Casarin <jb55@jb55.com>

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

### Public-domain parts

These parts need no notice; they are listed for completeness.

- SHA-1 in C by Steve Reid (`vendor/hash/sha1`): "100% Public Domain".
- SHA-256 by Igor Pavlov (`vendor/hash/sha256`): "Public domain".
- stb_image by Sean Barrett (`vendor/stb`): public domain (Unlicense) or MIT; TRIMASEL uses it under the public-domain option.
- miniaudio by David Reid (`vendor/miniaudio`): public domain (Unlicense) or MIT No Attribution; TRIMASEL uses it under the public-domain option.
- subprocess.h (https://github.com/sheredom/subprocess.h, `vendor/sheredom`): Unlicense (public domain).

## 5. Microsoft Visual C++ runtime

`msvcp140.dll`, `vcruntime140.dll`, and `vcruntime140_1.dll` (version 14.44.35211) are copied next to the conversion server so it runs on a PC without the Visual C++ Redistributable installed. They are Microsoft files, not open source, and are redistributed under the terms of the Microsoft Visual Studio license for distributable code.

[PENDING: confirm the redistribution terms of the toolchain used to build the conversion server (portable MSVC 14.44, V2 decision 3), or link the C++ runtime statically so these files are no longer shipped.]

## 6. Optional components downloaded on request

These components are not included in the TRIMASEL package. TRIMASEL downloads them only after you agree in the download dialog, which shows the same text. When the model is installed, a copy of this text is kept next to it (`zenz-v3.2-small-gguf.ATTRIBUTION.txt` in TRIMASEL's model folder) and on the About / License screen.

```text
Zenz v3.2 small (GGUF, Q5_K_M) - optional download, not included in TRIMASEL
Author: Miwa-Keita (Hugging Face)
Source: https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf
        revision ef3e66e3665fe6a19598e6578e9b88a994b647fd, file ggml-model-Q5_K_M.gguf
        73,871,936 bytes, SHA-256 29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673
License: Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)
         https://creativecommons.org/licenses/by-sa/4.0/legalcode
Based on: ku-nlp/gpt2-small-japanese-char (CC BY-SA 4.0)
          https://huggingface.co/ku-nlp/gpt2-small-japanese-char
Modifications: none. TRIMASEL downloads the file as published and only checks its SHA-256.
The model is provided "as is", without warranties (see Section 5 of the license).
TRIMASEL's MIT License does not apply to this model.
```

## 7. Components decided in later milestones

- [PENDING: `openvr_api.dll` (OpenVR, BSD-3-Clause): add its notice here if M2 ships the file instead of loading the copy installed with SteamVR.]
- The English word list for mixed Japanese and English typing (M3, `crates/trimasel-modeless/data/english.txt`, 2026-12-01) was written for TRIMASEL and is covered by TRIMASEL's MIT License. It contains no third-party data, so no separate notice is needed.

## 8. License texts

### 8.1 Apache License, Version 2.0

Applies to Abseil (Section 3.2) and to `prost` and `prost-derive` (Section 2). Text from the `LICENSE` file of `prost` 0.14.6.

```text
                              Apache License
                        Version 2.0, January 2004
                     http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

   "License" shall mean the terms and conditions for use, reproduction,
   and distribution as defined by Sections 1 through 9 of this document.

   "Licensor" shall mean the copyright owner or entity authorized by
   the copyright owner that is granting the License.

   "Legal Entity" shall mean the union of the acting entity and all
   other entities that control, are controlled by, or are under common
   control with that entity. For the purposes of this definition,
   "control" means (i) the power, direct or indirect, to cause the
   direction or management of such entity, whether by contract or
   otherwise, or (ii) ownership of fifty percent (50%) or more of the
   outstanding shares, or (iii) beneficial ownership of such entity.

   "You" (or "Your") shall mean an individual or Legal Entity
   exercising permissions granted by this License.

   "Source" form shall mean the preferred form for making modifications,
   including but not limited to software source code, documentation
   source, and configuration files.

   "Object" form shall mean any form resulting from mechanical
   transformation or translation of a Source form, including but
   not limited to compiled object code, generated documentation,
   and conversions to other media types.

   "Work" shall mean the work of authorship, whether in Source or
   Object form, made available under the License, as indicated by a
   copyright notice that is included in or attached to the work
   (an example is provided in the Appendix below).

   "Derivative Works" shall mean any work, whether in Source or Object
   form, that is based on (or derived from) the Work and for which the
   editorial revisions, annotations, elaborations, or other modifications
   represent, as a whole, an original work of authorship. For the purposes
   of this License, Derivative Works shall not include works that remain
   separable from, or merely link (or bind by name) to the interfaces of,
   the Work and Derivative Works thereof.

   "Contribution" shall mean any work of authorship, including
   the original version of the Work and any modifications or additions
   to that Work or Derivative Works thereof, that is intentionally
   submitted to Licensor for inclusion in the Work by the copyright owner
   or by an individual or Legal Entity authorized to submit on behalf of
   the copyright owner. For the purposes of this definition, "submitted"
   means any form of electronic, verbal, or written communication sent
   to the Licensor or its representatives, including but not limited to
   communication on electronic mailing lists, source code control systems,
   and issue tracking systems that are managed by, or on behalf of, the
   Licensor for the purpose of discussing and improving the Work, but
   excluding communication that is conspicuously marked or otherwise
   designated in writing by the copyright owner as "Not a Contribution."

   "Contributor" shall mean Licensor and any individual or Legal Entity
   on behalf of whom a Contribution has been received by Licensor and
   subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   copyright license to reproduce, prepare Derivative Works of,
   publicly display, publicly perform, sublicense, and distribute the
   Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   (except as stated in this section) patent license to make, have made,
   use, offer to sell, sell, import, and otherwise transfer the Work,
   where such license applies only to those patent claims licensable
   by such Contributor that are necessarily infringed by their
   Contribution(s) alone or by combination of their Contribution(s)
   with the Work to which such Contribution(s) was submitted. If You
   institute patent litigation against any entity (including a
   cross-claim or counterclaim in a lawsuit) alleging that the Work
   or a Contribution incorporated within the Work constitutes direct
   or contributory patent infringement, then any patent licenses
   granted to You under this License for that Work shall terminate
   as of the date such litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the
   Work or Derivative Works thereof in any medium, with or without
   modifications, and in Source or Object form, provided that You
   meet the following conditions:

   (a) You must give any other recipients of the Work or
       Derivative Works a copy of this License; and

   (b) You must cause any modified files to carry prominent notices
       stating that You changed the files; and

   (c) You must retain, in the Source form of any Derivative Works
       that You distribute, all copyright, patent, trademark, and
       attribution notices from the Source form of the Work,
       excluding those notices that do not pertain to any part of
       the Derivative Works; and

   (d) If the Work includes a "NOTICE" text file as part of its
       distribution, then any Derivative Works that You distribute must
       include a readable copy of the attribution notices contained
       within such NOTICE file, excluding those notices that do not
       pertain to any part of the Derivative Works, in at least one
       of the following places: within a NOTICE text file distributed
       as part of the Derivative Works; within the Source form or
       documentation, if provided along with the Derivative Works; or,
       within a display generated by the Derivative Works, if and
       wherever such third-party notices normally appear. The contents
       of the NOTICE file are for informational purposes only and
       do not modify the License. You may add Your own attribution
       notices within Derivative Works that You distribute, alongside
       or as an addendum to the NOTICE text from the Work, provided
       that such additional attribution notices cannot be construed
       as modifying the License.

   You may add Your own copyright statement to Your modifications and
   may provide additional or different license terms and conditions
   for use, reproduction, or distribution of Your modifications, or
   for any such Derivative Works as a whole, provided Your use,
   reproduction, and distribution of the Work otherwise complies with
   the conditions stated in this License.

5. Submission of Contributions. Unless You explicitly state otherwise,
   any Contribution intentionally submitted for inclusion in the Work
   by You to the Licensor shall be under the terms and conditions of
   this License, without any additional terms or conditions.
   Notwithstanding the above, nothing herein shall supersede or modify
   the terms of any separate license agreement you may have executed
   with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade
   names, trademarks, service marks, or product names of the Licensor,
   except as required for reasonable and customary use in describing the
   origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or
   agreed to in writing, Licensor provides the Work (and each
   Contributor provides its Contributions) on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
   implied, including, without limitation, any warranties or conditions
   of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
   PARTICULAR PURPOSE. You are solely responsible for determining the
   appropriateness of using or redistributing the Work and assume any
   risks associated with Your exercise of permissions under this License.

8. Limitation of Liability. In no event and under no legal theory,
   whether in tort (including negligence), contract, or otherwise,
   unless required by applicable law (such as deliberate and grossly
   negligent acts) or agreed to in writing, shall any Contributor be
   liable to You for damages, including any direct, indirect, special,
   incidental, or consequential damages of any character arising as a
   result of this License or out of the use or inability to use the
   Work (including but not limited to damages for loss of goodwill,
   work stoppage, computer failure or malfunction, or any and all
   other commercial damages or losses), even if such Contributor
   has been advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing
   the Work or Derivative Works thereof, You may choose to offer,
   and charge a fee for, acceptance of support, warranty, indemnity,
   or other liability obligations and/or rights consistent with this
   License. However, in accepting such obligations, You may act only
   on Your own behalf and on Your sole responsibility, not on behalf
   of any other Contributor, and only if You agree to indemnify,
   defend, and hold each Contributor harmless for any liability
   incurred by, or claims asserted against, such Contributor by reason
   of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS

APPENDIX: How to apply the Apache License to your work.

   To apply the Apache License to your work, attach the following
   boilerplate notice, with the fields enclosed by brackets "[]"
   replaced with your own identifying information. (Don't include
   the brackets!)  The text should be enclosed in the appropriate
   comment syntax for the file format. We also recommend that a
   file or class name and description of purpose be included on the
   same "printed page" as the copyright notice for easier
   identification within third-party archives.

Copyright [yyyy] [name of copyright owner]

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

	http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
```

### 8.2 Unicode License v3

Applies to the Unicode data in `unicode-ident` (Section 2). Text from the `LICENSE-UNICODE` file of `unicode-ident` 1.0.27.

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2023 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```

---

# 日本語

TRIMASEL は MIT ライセンス（`LICENSE` を参照）で配布しています。Windows 向け配布物には、ほかのプロジェクトのプログラムとデータも入っています。それぞれのライセンスはそのまま適用され、このファイルには各作者が求める表記を載せています。TRIMASEL の「このアプリについて／ライセンス」画面にも同じ内容が表示されます。

英語版を正本とします。ライセンス本文は原文の英語のまま英語版の各節に載せ、この日本語版では翻訳しません。ライセンス本文は 2026-12-01 に、各節に記した上流のソース（Mozkey `v1.1.0` の `7f8af6b`、llama.cpp `v0.7.0` の `620d222`、2節の crates.io のパッケージ）から取得しました。このファイルはライセンス本文の読み取りの記録であり、法的助言ではありません。

**リリースの条件**: 英語版で `[PENDING: …]` と印を付けた行は、まだ確認できていない事項です。この印が1つでも残っている間、`scripts/assemble-beta-package.ps1` はリリース用の配布物を作りません。

## 1. 配布物に含まれるもの

| 配布物内のパス | 内容 | 出典 | ライセンス |
|---|---|---|---|
| `trimasel.exe` | TRIMASEL 本体 | このリポジトリ | MIT（`LICENSE`） |
| `trimasel.exe` | TRIMASEL に組み込まれる Rust クレート | 2節 | Apache-2.0、MIT |
| `conversion\mozc_server.exe` | Mozc の変換サーバーと Mozc のオープンソース辞書（TRIMASEL の Mozkey フォークからビルド） | 3節 | BSD-3-Clause。辞書は IPAdic と ICOT の条件、およびパブリックドメイン |
| `conversion\mozc_zenz_scorer.exe` | Mozkey の Zenz スコアラー | 3節 | BSD-3-Clause |
| `conversion\trimasel_mozc_launcher.exe` | 変換サーバーを起動する補助プログラム | 3節 | BSD-3-Clause |
| `conversion\llama-server.exe` | llama.cpp の推論サーバー（ソースからビルド） | 4節 | MIT、BSD-2-Clause、パブリックドメインの部品 |
| `conversion\msvcp140.dll`、`conversion\vcruntime140.dll`、`conversion\vcruntime140_1.dll` | Microsoft Visual C++ ランタイム | 5節 | Microsoft の再頒布可能ファイル |
| `LICENSE`、`NOTICE.md` | ライセンスの文書 | このリポジトリ | — |

配布物に含まれないもの:

- Zenz モデル。条件に同意したうえで、TRIMASEL からダウンロードできます（6節）。
- Mozc の GUI ツールと、それが必要とする Qt ライブラリ。TRIMASEL はビルドしません。
- Mozkey の `daily` 辞書プロファイル。TRIMASEL はオープンソース辞書だけでビルドします。
- 日本郵便の郵便番号データ。Mozc のオープンソース辞書には含まれていません。
- フォント。TRIMASEL は Windows に入っているフォントを使います。

## 2. `trimasel.exe` に含まれる Rust クレート

一覧とライセンスは英語版2節の表のとおりです。「build only」と記したクレートはビルド時にだけ動き、`trimasel.exe` には含まれません。`Cargo.lock` と一致させるために載せています。`Cargo.lock` にあるクレートがこの表に無いと、`crates/trimasel-models` の単体試験が失敗します。M5 で追加したクレート（ローカルプロトコルの JSON 処理）は表と表記に載せ済みで、M3 はサードパーティのクレートを追加していません。M2 で追加されるクレートは、リリース用の配布物を作る前にこの表と表記へ加える必要があります（確認待ち）。

## 3. 変換サーバー（`conversion\`）

`mozc_server.exe`、`mozc_zenz_scorer.exe`、`trimasel_mozc_launcher.exe` は、https://github.com/kein5/mozkey のブランチ `trimasel/v1.1.0` からソースでビルドします。このブランチは Mozkey `v1.1.0`（https://github.com/koyasi777/mozkey、コミット `7f8af6b`）から始まり、Mozkey は Mozc（https://github.com/google/mozc）を土台にしています。TRIMASEL の変更（オープンソース辞書のみ、パイプとプロファイルの名前の分離、起動補助プログラム）はこのブランチで公開しています。Mozkey 由来のコードは Mozc と同じ BSD-3-Clause の条件で配布されます。

Mozc の著作権表示と条件、辞書（NAIST の IPAdic、ICOT、沖縄辞書）の表記、Mozc のクレジットに載っている部品（Abseil、Protocol Buffers、Japanese Usage Dictionary、Tamachi Phonetic Kanji Alphabet、Windows Implementation Library）の表記は、英語版3節に原文で載せています。これら3つの実行ファイルに実際にリンクされる部品の一覧は、フォークのビルド構成で確認する必要があります（確認待ち）。

## 4. 推論サーバー（`conversion\llama-server.exe`）

llama.cpp `v0.7.0`（https://github.com/ggml-org/llama.cpp、コミット `620d222`）に Mozkey の2つのパッチを当て、ソースからビルドします。llama.cpp、cpp-httplib、JSON for Modern C++、xxHash、rotate-bits の表記は英語版4節に原文で載せています。SHA-1、SHA-256、stb_image、miniaudio、subprocess.h はパブリックドメインとして利用します。Web UI の資産や TLS ライブラリが組み込まれているかどうかは、配布する `llama-server.exe` のビルド設定で確認する必要があります（確認待ち）。

## 5. Microsoft Visual C++ ランタイム

`msvcp140.dll`、`vcruntime140.dll`、`vcruntime140_1.dll`（版 14.44.35211）は、Visual C++ 再頒布可能パッケージが入っていない PC でも変換サーバーが動くように同梱しています。これらはオープンソースではない Microsoft のファイルで、Microsoft Visual Studio のライセンスが定める再頒布可能コードの条件で再頒布します。ビルドに使ったツールチェーン（ポータブル MSVC 14.44、V2 の判断3）の再頒布条件を確認するか、C++ ランタイムを静的リンクしてこれらのファイルを同梱しない構成にする必要があります（確認待ち）。

## 6. 必要なときにダウンロードする任意の部品

次の部品は TRIMASEL の配布物に含まれません。ダウンロード画面で同意したときだけ TRIMASEL がダウンロードし、その画面にも同じ表記を表示します。モデルを導入している間は、TRIMASEL のモデルフォルダーにあるモデルの隣のファイル（`zenz-v3.2-small-gguf.ATTRIBUTION.txt`）と「このアプリについて／ライセンス」画面にも、この表記が残ります。

```text
Zenz v3.2 small（GGUF、Q5_K_M）— 任意でダウンロードするモデル（TRIMASELには含まれません）
作者: Miwa-Keita（Hugging Face）
入手元: https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf
        リビジョン ef3e66e3665fe6a19598e6578e9b88a994b647fd、ファイル ggml-model-Q5_K_M.gguf
        73,871,936バイト、SHA-256 29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673
ライセンス: クリエイティブ・コモンズ 表示-継承 4.0 国際（CC BY-SA 4.0）
            https://creativecommons.org/licenses/by-sa/4.0/legalcode.ja
基盤モデル: ku-nlp/gpt2-small-japanese-char（CC BY-SA 4.0）
            https://huggingface.co/ku-nlp/gpt2-small-japanese-char
改変: なし。公開されているファイルをそのままダウンロードし、SHA-256を照合するだけです。
このモデルは無保証で提供されます（ライセンス第5条）。
このモデルにはTRIMASELのMITライセンスは適用されません。
```

## 7. 後のマイルストーンで決まる部品

- `openvr_api.dll`（OpenVR、BSD-3-Clause）: M2 で SteamVR に付属するファイルを読み込まず同梱する場合は、ここに表記を加えます（確認待ち）。
- 日英混在入力のための英単語リスト（M3、`crates/trimasel-modeless/data/english.txt`、2026-12-01）: TRIMASEL のために作成したもので、TRIMASEL の MIT ライセンスに含まれます。サードパーティのデータを含まないため、個別の表記は不要です。

## 8. ライセンス本文

Apache License 2.0（Abseil、`prost`、`prost-derive` に適用）と Unicode License v3（`unicode-ident` の Unicode データに適用）の全文は、英語版8節に原文で載せています。
