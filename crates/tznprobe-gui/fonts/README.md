# Fonts in the desktop app

The app compiles these files in, so it looks the same on every system and
matches the user guide. Each is the unmodified upstream file.

| File | Source | SHA-256 |
| --- | --- | --- |
| `Inter-Regular.ttf` | Inter 4.1, `extras/ttf/` in `Inter-4.1.zip` from <https://github.com/rsms/inter/releases/tag/v4.1> | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` |
| `Inter-SemiBold.ttf` | same archive | `78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3` |
| `RobotoMono-Regular.ttf` | `fonts/ttf/` at commit `7bf0b33178844cc7d0c9915b746ece1be7f46bea` of <https://github.com/googlefonts/RobotoMono> | `af0bff7599c3df3831755c16e39b3c496df74b8c8d8a1161b14dc8461be17cb4` |

Both families are under the SIL Open Font License 1.1. `Inter-LICENSE.txt`
and `RobotoMono-LICENSE.txt` are the upstream license files. Release
packages carry them in `THIRD-PARTY.txt`; `dev/release.py` adds every
`*-LICENSE.txt` in this folder.

To update a font, replace the file and its license from the upstream
release, update this table, and check the app in both themes. Do not
rename a family or edit a font file. Keep the upstream notices with it.
