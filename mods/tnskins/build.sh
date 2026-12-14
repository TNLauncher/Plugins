#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
mc=${1:?Pass the TNLauncher data directory containing Minecraft 26.4 and Fabric}
jdk=${JAVA_HOME:-"$mc/runtime/java-runtime-epsilon"}/bin
cp="$mc/versions/26.4/26.4.jar:$(find "$mc/libraries" -name '*.jar' | paste -sd:)"
out=target/tnskins-1.0.0+26.4.jar
rm -rf target/classes
"$jdk/javac" --release 25 -proc:none -cp "$cp" -d target/classes src/*.java
"$jdk/jar" --create --file "$out" -C target/classes . -C resources .
"$jdk/javac" --release 25 -proc:none -cp "$out:$cp" -d target/test test/*.java
"$jdk/java" -ea -cp "target/test:$out:$cp" fun.tnlauncher.skins.SkinCheck
echo "$out"
