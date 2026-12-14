# TNLauncher Skins for Fabric 26.4

Install one copy of `tnskins-1.0.0+26.4.jar` in the instance's `mods` directory and restart Minecraft. Use Fabric Loader 0.20.1 or later, Java 25 and the TNLauncher account plugin with authlib-injector. Each viewer needs the mod. No server installation is required.

The client uses its own account UUID for the local skin. For other players with standard offline UUIDs, it looks up the displayed name through the active profile provider. The provider receives those names. Only signed skins from `https://api.tnlauncher.fun/textures/` are displayed. Minecraft keeps its original skin while loading or on failure. Lookups are cached for two minutes. Rejoin to refresh.

This changes appearance only. An offline name does not prove account ownership. Servers that assign arbitrary UUIDs to other players keep control of those skins.

## Build and check

From this directory on Linux, after installing the game and Fabric in TNLauncher, run

```sh
./build.sh "$HOME/.local/share/dev.thenofis.tnlauncher"
```

The script compiles against the installed game and bundled libraries, runs local checks and writes the mod to `target/`. Set `JAVA_HOME` to use another JDK 25. No game classes are included in the JAR.
