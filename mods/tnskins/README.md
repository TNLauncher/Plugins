# TNLauncher Skins for Fabric 26.4

Install one copy of `tnskins-1.1.0+26.4.jar` in the instance's `mods` directory and restart Minecraft. Use Fabric Loader 0.20.1 or later, Java 25 and the TNLauncher account plugin with authlib-injector. Each viewer needs the mod. No server installation is required.

The client uses its own account UUID for the local skin. For other players it sends the game profile name to the active profile provider, regardless of the UUID assigned by the server. Matching is case-insensitive. Only signed skins from `https://api.tnlauncher.fun/textures/` are displayed. A signed TNLauncher skin takes priority over the server skin. Minecraft keeps the server skin while loading, when there is no match or when verification fails. Lookups are cached for two minutes. Rejoin to refresh.

This changes appearance only. Players sharing a name can display the same skin even when they have different UUIDs. A matching skin does not prove account ownership.

## Build and check

From this directory on Linux, after installing the game and Fabric in TNLauncher, run

```sh
./build.sh "$HOME/.local/share/dev.thenofis.tnlauncher"
```

The script compiles against the installed game and bundled libraries, runs local checks and writes the mod to `target/`. Set `JAVA_HOME` to use another JDK 25. No game classes are included in the JAR.
