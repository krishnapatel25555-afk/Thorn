# Source packages and C interop

From this directory:

```sh
thorn deps
thorn check --library --diagnostic-format=json
thorn test
thorn run -- Vega
```

The last line prints `car: Vega 71.425`. The converted time comes from a
pinned, pure-Thorn [library](vendor/units/src/lib.th); the label comes from
[bridge.c](native/bridge.c). No registry or generated files are needed before
the first build. The owner deliberately enables this C file in [the manifest](thorn.toml).
A normal dependency cannot supply a native hook.

The bridge promises its bytes are UTF-8, gives the caller a length rather than
a NUL-terminated string, and supplies its own cleanup for owned results.
An error here uses a static string with no cleanup. See the
[ownership contract](../../docs/projects.md#native-c-bridge). To update the
vendored library, review the changes, run `thorn lock`, then commit the
changed source and lock together.
