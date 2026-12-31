# Changelog

## [0.2.0](https://github.com/upayanmazumder/penumbra/compare/v0.1.0...v0.2.0) (2026-12-31)


### Features

* **audio:** captured system audio and detected beats ([#24](https://github.com/upayanmazumder/penumbra/issues/24)) ([fa364a3](https://github.com/upayanmazumder/penumbra/commit/fa364a387a5ceb8f7722c648ef8dcc96a1f27ecb))
* **cli:** added the penumbra command line ([#30](https://github.com/upayanmazumder/penumbra/issues/30)) ([f57562f](https://github.com/upayanmazumder/penumbra/commit/f57562fa58ec6fc8f55d728c250782946950cbfa))
* **core:** added the shared contract crate ([#20](https://github.com/upayanmazumder/penumbra/issues/20)) ([fa3c6e7](https://github.com/upayanmazumder/penumbra/commit/fa3c6e7eb253d4b1e8b43f30472024dc3834a5ad))
* **cover:** added the full-screen cover viewer ([#32](https://github.com/upayanmazumder/penumbra/issues/32)) ([d8d446c](https://github.com/upayanmazumder/penumbra/commit/d8d446c50040b746b5c657c650b9b5a205818dab))
* **daemon:** added tray, theme export and desktop signals ([#42](https://github.com/upayanmazumder/penumbra/issues/42)) ([ace5b51](https://github.com/upayanmazumder/penumbra/commit/ace5b51009f66e83c0cac5fb07bdbf9a29425915))
* **daemon:** composed the penumbrad daemon ([#41](https://github.com/upayanmazumder/penumbra/issues/41)) ([1069b93](https://github.com/upayanmazumder/penumbra/commit/1069b9398baa1aa7375d11b0c4b520e83c2586bc))
* **desktop:** watched fullscreen, GameMode and notifications ([#26](https://github.com/upayanmazumder/penumbra/issues/26)) ([3e6b282](https://github.com/upayanmazumder/penumbra/commit/3e6b282fdf34c3b628f3c919a81e33b4beca2aa0))
* **ipc:** defined the dev.upayan.Penumbra1 D-Bus interface ([#22](https://github.com/upayanmazumder/penumbra/issues/22)) ([9499ba8](https://github.com/upayanmazumder/penumbra/commit/9499ba8f5b6075843a42928773b0d094ba0396dd))
* **lock:** added the penumbra-lock screen locker ([#36](https://github.com/upayanmazumder/penumbra/issues/36)) ([15e6987](https://github.com/upayanmazumder/penumbra/commit/15e6987d43482b3ae3adea54611ae72a16e8a426))
* **media:** tracked MPRIS players and fetched cover art ([#23](https://github.com/upayanmazumder/penumbra/issues/23)) ([45f2a95](https://github.com/upayanmazumder/penumbra/commit/45f2a959bfbe0c01a51479c5fd0ad35e4baf3497))
* **palette:** extracted two colors from album art ([#21](https://github.com/upayanmazumder/penumbra/issues/21)) ([612aac3](https://github.com/upayanmazumder/penumbra/commit/612aac36bcd9d2564ea4f0360af0ac370badf272))
* **plugins:** ran hooks, Lua and WASM plugins ([#27](https://github.com/upayanmazumder/penumbra/issues/27)) ([b010a37](https://github.com/upayanmazumder/penumbra/commit/b010a371197436594baf0078025c5d972a6d29ac))
* **render:** rendered edge effects with wgpu ([#25](https://github.com/upayanmazumder/penumbra/issues/25)) ([85d1546](https://github.com/upayanmazumder/penumbra/commit/85d1546fa1b8bc169924c7d5ff6107aca3a242a9))
* **settings:** added the GTK settings app ([#35](https://github.com/upayanmazumder/penumbra/issues/35)) ([62f207d](https://github.com/upayanmazumder/penumbra/commit/62f207d5de835079c9b1390ae7ba656c3e8e3532))
* **surface:** drew click-through edge strips on Wayland and X11 ([#33](https://github.com/upayanmazumder/penumbra/issues/33)) ([92e10f6](https://github.com/upayanmazumder/penumbra/commit/92e10f611a8a80731437fbd2f0113054e3bacd83))


### Bug Fixes

* **build:** ran install steps in order under make -j ([#58](https://github.com/upayanmazumder/penumbra/issues/58)) ([ac965a6](https://github.com/upayanmazumder/penumbra/commit/ac965a60aa4eb473e3b8e417096392eb423e65a1))
* **deps:** updated zbus to fix RUSTSEC-2026-0724 ([#62](https://github.com/upayanmazumder/penumbra/issues/62)) ([72ed89c](https://github.com/upayanmazumder/penumbra/commit/72ed89c74a58e3110c713fadd02efc50ac347a56))
* **desktop:** reported fullscreen windows on Hyprland ([#29](https://github.com/upayanmazumder/penumbra/issues/29)) ([71cbd0f](https://github.com/upayanmazumder/penumbra/commit/71cbd0fff29683f1a6e2a31320a11de3ec55472c))
* **media:** preferred the player that has cover art ([#60](https://github.com/upayanmazumder/penumbra/issues/60)) ([27bc7e2](https://github.com/upayanmazumder/penumbra/commit/27bc7e29ba1e2f51d085a05a200bde09ed149a05))
* **media:** reread the playing player every two seconds ([#51](https://github.com/upayanmazumder/penumbra/issues/51)) ([3450c33](https://github.com/upayanmazumder/penumbra/commit/3450c335c5214824d8601b7b7df2045f1f360a96))
* **packaging:** fixed the git version and C flags in AUR builds ([#46](https://github.com/upayanmazumder/penumbra/issues/46)) ([566c993](https://github.com/upayanmazumder/penumbra/commit/566c99302cf5827f3d60b75188115182126dd078))
* **render:** reported effect errors in the user file ([#34](https://github.com/upayanmazumder/penumbra/issues/34)) ([aa36ab1](https://github.com/upayanmazumder/penumbra/commit/aa36ab193f41f7ae282fa5344aaa2fef87939de4))
* **render:** rotated glow colors and swells counterclockwise ([#56](https://github.com/upayanmazumder/penumbra/issues/56)) ([b530135](https://github.com/upayanmazumder/penumbra/commit/b5301358bc90bafae5967e2e9745fe0c10066645))
* **render:** slimmed the edge glow and brightened the palette ([#50](https://github.com/upayanmazumder/penumbra/issues/50)) ([1cb102c](https://github.com/upayanmazumder/penumbra/commit/1cb102c59e5d4b03c004251d16379ead113a59a0))
* **surface:** used the fractional scale for output size ([#38](https://github.com/upayanmazumder/penumbra/issues/38)) ([21cb57b](https://github.com/upayanmazumder/penumbra/commit/21cb57b7bbd127e27cec1ddc82a019386dc9b40f))
* **test:** isolated local tests from the desktop bus ([#40](https://github.com/upayanmazumder/penumbra/issues/40)) ([01bc0af](https://github.com/upayanmazumder/penumbra/commit/01bc0afc8bc11f8bd260b8b3c3ecda3ad34dc995))
