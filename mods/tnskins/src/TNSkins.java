package fun.tnlauncher.skins;

import com.google.common.cache.Cache;
import com.google.common.cache.CacheBuilder;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.ProfileLookupCallback;
import com.mojang.authlib.SignatureState;
import java.time.Duration;
import java.util.Locale;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.server.Services;
import net.minecraft.util.Util;
import net.minecraft.world.entity.player.PlayerSkin;

public final class TNSkins {
    private static final Cache<String, CompletableFuture<Optional<GameProfile>>> PROFILES =
        CacheBuilder.newBuilder().maximumSize(512).expireAfterWrite(Duration.ofMinutes(2)).build();

    public static Supplier<PlayerSkin> lookup(Minecraft client, GameProfile player, Supplier<PlayerSkin> original) {
        if (!eligible(player)) return original;
        var user = client.getUser();
        boolean self = player.name().equalsIgnoreCase(user.getName());

        var services = client.services();
        var skins = client.getSkinManager();
        var id = self ? user.getProfileId() : null;
        var profile = PROFILES.asMap().computeIfAbsent(player.name().toLowerCase(Locale.ROOT), name ->
            CompletableFuture.supplyAsync(() -> resolve(services, name, id), Util.nonCriticalIoPool()));
        var skin = profile.thenComposeAsync(result -> result.map(skins::get)
            .orElseGet(() -> CompletableFuture.completedFuture(Optional.empty())), client);
        return preferSigned(skin, original);
    }

    static Supplier<PlayerSkin> preferSigned(CompletableFuture<Optional<PlayerSkin>> skin, Supplier<PlayerSkin> original) {
        var ready = skin.thenApply(result -> result.filter(PlayerSkin::secure)).exceptionally(error -> Optional.empty());
        return () -> ready.getNow(Optional.empty()).orElseGet(original);
    }

    static boolean eligible(GameProfile player) {
        // Server UUIDs can be arbitrary. A name match is only used for rendering.
        return player.name().matches("[A-Za-z0-9_]{3,16}");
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
