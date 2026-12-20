# Built-in PS2SDK IOP Drivers (`toolchains/irx/`)

These prebuilt IOP `.irx` driver modules are redistributed from the official open-source **[ps2dev/ps2sdk v2.0.0](https://github.com/ps2dev/ps2dev/releases/tag/v2.0.0)** release under the **Academic Free License v2.0 (AFL-2.0)**.

## Automatic Opt-In Embedding

RustedPS2's compile-time macros automatically search `<your-project>/irx/` first (allowing per-project overrides) and fall back to this `toolchains/irx/` directory:

- `ps2::embed_net_irx!("irx")` → `ps2dev9.irx`, `netman.irx`, `smap.irx`, `ps2ip-nm.irx`, `ps2ips.irx`
- `ps2::embed_usb_irx!("irx")` → `usbd.irx`, `bdm.irx`, `bdmfs_fatfs.irx`, `usbmass_bd.irx`, `usbhdfsd.irx`
- `ps2::embed_hdd_irx!("irx")` → `iomanX.irx`, `fileXio.irx`, `ps2dev9.irx`, `ps2atad.irx`, `ps2hdd.irx`, `ps2fs.irx`, `cdfs.irx`

Projects that do not invoke these macros embed **0 bytes** of IRX drivers.
