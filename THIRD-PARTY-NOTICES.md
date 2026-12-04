# Third-party notices

Open Gen Studio is licensed under the [Elastic License 2.0](LICENSE). This file lists third-party files that are committed to this repository and shipped inside the app as they are. Those files stay under their own licenses, not ours.

Libraries pulled in as dependencies (npm packages in `package.json`, Rust crates in `backend/Cargo.toml`) keep their own licenses, which ship with each package.

## Microsoft Visual C++ runtime

- **Files:** `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`, `msvcp140_1.dll`, `msvcp140_2.dll`, `concrt140.dll`, `vcomp140.dll` (x64, version 14.51.36247.0)
- **Where:** [`backend/resources/vc140/`](backend/resources/vc140/README.md), embedded in the app and written next to the portable Python that runs ComfyUI
- **Copyright:** © Microsoft Corporation. All rights reserved.
- **License:** redistributed unmodified as "Distributable Code" of the Microsoft Visual C++ redistributable, under the [Microsoft Visual Studio license terms](https://visualstudio.microsoft.com/license-terms/). The same runtime is available from Microsoft as the [Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist).
- **Integrity:** each file is signed by Microsoft, and its SHA-256 is pinned in [`backend/resources/vc140/README.md`](backend/resources/vc140/README.md#pinned-files) and checked by the backend tests.
