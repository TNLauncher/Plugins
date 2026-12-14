package fun.tnlauncher.skins;

import com.google.common.cache.Cache;
import com.google.common.cache.CacheBuilder;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.ProfileLookupCallback;
import com.mojang.authlib.SignatureState;
import java.time.Duration;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.core.UUIDUtil;
import net.minecraft.server.Services;
import net.minecraft.util.Util;
import net.minecraft.world.entity.player.PlayerSkin;

public final class TNSkins {
    private static final Cache<String, CompletableFuture<Optional<GameProfile>>> PROFILES =
        CacheBuilder.newBuilder().maximumSize(512).expireAfterWrite(Duration.ofMinutes(2)).build();

    public static Supplier<PlayerSkin> lookup(Minecraft client, GameProfile player, Supplier<PlayerSkin> original) {
        var user = client.getUser();
        boolean self = player.name().equalsIgnoreCase(user.getName());
        if (!eligible(player, self)) return original;

        var services = client.services();
        var skins = client.getSkinManager();
        var id = self ? user.getProfileId() : null;
        var profile = PROFILES.asMap().computeIfAbsent(player.name(), name ->
            CompletableFuture.supplyAsync(() -> resolve(services, name, id), Util.nonCriticalIoPool()));
        var skin = profile.thenComposeAsync(result -> result.map(skins::get)
            .orElseGet(() -> CompletableFuture.completedFuture(Optional.empty())), client)
            .exceptionally(error -> Optional.empty());
        return () -> skin.getNow(Optional.empty()).filter(PlayerSkin::secure).orElseGet(original);
    }

    static boolean eligible(GameProfile player, boolean self) {
        return player.name().matches("[A-Za-z0-9_]{3,16}") &&
            (self || player.id().equals(UUIDUtil.createOfflinePlayerUUID(player.name())));
    }

    static Optional<GameProfile> resolve(Services services, String name, UUID localId) {
        UUID id = localId;
        if (id == null) {
            // authlib-injector routes the batch lookup to TNLauncher's Yggdrasil API.
            class Lookup implements ProfileLookupCallback {
                UUID found;
                public void onProfileLookupSucceeded(String match, UUID uuid) {
                    if (name.equalsIgnoreCase(match)) found = uuid;
                }
                public void onProfileLookupFailed(String match, Exception error) {}
            }
            var lookup = new Lookup();
            services.profileRepository().findProfilesByNames(new String[]{name}, lookup);
            id = lookup.found;
        }
        if (id == null) return Optional.empty();
        var session = services.sessionService();
        var result = session.fetchProfile(id, true);
        if (result == null || !name.equalsIgnoreCase(result.profile().name())) return Optional.empty();
        var textures = session.getTextures(result.profile());
        if (textures.signatureState() != SignatureState.SIGNED || textures.skin() == null ||
            !textures.skin().getUrl().startsWith("https://api.tnlauncher.fun/textures/")) return Optional.empty();
        return Optional.of(result.profile());
    }
}
