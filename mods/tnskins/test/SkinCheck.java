package fun.tnlauncher.skins;

import com.mojang.authlib.GameProfile;
import com.mojang.authlib.services.MinecraftServicesDiscoveryService;
import java.io.File;
import java.net.Proxy;
import java.util.Locale;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import net.minecraft.core.UUIDUtil;
import net.minecraft.server.Services;
import net.minecraft.world.entity.player.PlayerSkin;

public class SkinCheck {
    public static void main(String[] args) {
        var offline = UUIDUtil.createOfflineProfile("PlayerOne");
        var custom = new GameProfile(UUID.randomUUID(), offline.name());
        assert TNSkins.eligible(offline);
        assert TNSkins.eligible(custom);
        assert !TNSkins.eligible(UUIDUtil.createOfflineProfile("bad name"));

        var server = new PlayerSkin(null, null, null, null, true);
        var tn = new PlayerSkin(null, null, null, null, true);
        var pending = new CompletableFuture<Optional<PlayerSkin>>();
        var skin = TNSkins.preferSigned(pending, () -> server);
        assert skin.get() == server;
        pending.complete(Optional.of(tn));
        assert skin.get() == tn;
        var unsigned = new PlayerSkin(null, null, null, null, false);
        assert TNSkins.preferSigned(CompletableFuture.completedFuture(Optional.of(unsigned)), () -> server).get() == server;
        assert TNSkins.preferSigned(CompletableFuture.completedFuture(Optional.empty()), () -> server).get() == server;
        assert TNSkins.preferSigned(CompletableFuture.failedFuture(new RuntimeException()), () -> server).get() == server;

        if (args.length == 0) return;
        var discovery = MinecraftServicesDiscoveryService.create(Proxy.NO_PROXY, "26.4");
        var services = Services.create(discovery, new File("."));
        var remote = TNSkins.resolve(services, args[0].toLowerCase(Locale.ROOT), null).orElseThrow();
        var local = TNSkins.resolve(services, args[0], remote.id()).orElseThrow();
        assert local.id().equals(remote.id());
        assert TNSkins.resolve(services, "OtherName", remote.id()).isEmpty();
        System.out.println("Signed skin resolved for both local and remote profiles");
        System.exit(0);
    }
}
