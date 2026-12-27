# Changes for rust-sl

This is [`physx-sys` 0.8.2](https://crates.io/crates/physx-sys/0.8.2), which contains PhysX 4.1.1,
without its examples, build scripts and other files a build does not need. Two files of
`PhysX/physx/source/physxcharacterkinematic/src` differ, both marked with `rust-sl`:

- `CctCharacterController.cpp`: the second try of a move that ran into something too steep undid an
  upward motion it never made, so players dropped by the height of a step. PhysX 5 has the same fix,
  and Unity's PhysX behaves as if it had it.
- `CctCharacterControllerCallbacks.cpp`: the corners of a box are added up in the order Unity's
  build does it. The last bit of the result decides whether a vertical side leans in or out, and so
  whether a player gets onto a crate or stays in front of it.

The test `moves_end_where_the_original_ends_them` in `sl-game` compares both with the original.
