# Microsoft VC++ 2015–2022 runtime (x64)

App-local copies of the Microsoft Visual C++ runtime DLLs that portable Python and PyTorch need. They are embedded in the app (`include_bytes!` in `backend/src/comfy/vc_redist.rs`) and written next to `python_embeded\python.exe`, so portable Python starts on clean PCs and MSIX VMs without a machine-wide VC++ install.

They are Microsoft's code, not ours. They are redistributed under the Visual C++ redistributable ("Distributable Code") terms of the Visual Studio license, and are not covered by this project's license. See [THIRD-PARTY-NOTICES.md](../../../THIRD-PARTY-NOTICES.md#microsoft-visual-c-runtime).

## Pinned files

Version **14.51.36247.0**, each signed by Microsoft Corporation. The SHA-256 of every file is pinned in `BUNDLED_RUNTIME` in `backend/src/comfy/vc_redist.rs`. Its tests fail when a file here no longer matches its pin, or isn't signed by Microsoft.

| File                 | SHA-256                                                            |
| -------------------- | ------------------------------------------------------------------ |
| `vcruntime140.dll`   | `d1f4225df2cd877dbf130d5668a021dce3f94118455ff5ec952061c30afc9ce7` |
| `vcruntime140_1.dll` | `a7146c08f89fe5b04541ab507cdb59ff7b44534d4ba3c668a426c6450a03434e` |
| `msvcp140.dll`       | `7c26614e1d733892c2deac7e245ce115504b1d80592dd0a01b08e3e5a55f89ca` |
| `msvcp140_1.dll`     | `206c931bf90fdad8816de3b5e2ef80b2bcaa9406c89ecc05fe6fddffe251e982` |
| `msvcp140_2.dll`     | `d50d7883f20d1dc6191768d3746f52dd9cac89c346ffaed5be1f110c2f34a838` |
| `concrt140.dll`      | `54716f0738af891f283d213b5c8d11b25896bb8ee3097d301eae718560cf974e` |
| `vcomp140.dll`       | `95d4ce4a6802d1e18b5e0e1722cc30ea72ca7e033f83828f05c0b7b993fe7cbf` |

These copies were taken from `%SystemRoot%\System32` (where Microsoft's VC++ redistributable installs them). The next refresh should use the steps below.

## Refreshing them

Refresh all seven together (the app writes them as one matched set), from Microsoft's redistributable files rather than System32, so the source is the one the license names:

1. Take them from a Visual Studio install with the C++ workload: `VC\Redist\MSVC\<version>\x64\Microsoft.VC14x.CRT\` for all but `vcomp140.dll`, which is in `...\x64\Microsoft.VC14x.OpenMP\`. Use a version at least as new as the one above.
2. Check each one is signed by Microsoft: `Get-AuthenticodeSignature <file>` shows `Valid` and `O=Microsoft Corporation`.
3. Print the new hashes with `Get-FileHash -Algorithm SHA256 *.dll`, then update `BUNDLED_RUNTIME` in `vc_redist.rs`, the table above, the version above and in `THIRD-PARTY-NOTICES.md`.
4. Run `bun run test:rust -- vc_redist`.
