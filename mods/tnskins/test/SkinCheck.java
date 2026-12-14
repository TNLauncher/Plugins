package fun.tnlauncher.skins;

import com.mojang.authlib.GameProfile;
import com.mojang.authlib.services.MinecraftServicesDiscoveryService;
import java.io.File;
import java.net.Proxy;
import java.util.UUID;
import net.minecraft.core.UUIDUtil;
import net.minecraft.server.Services;

public class SkinCheck {
    public static void main(String[] args) {
        var offline = UUIDUtil.createOfflineProfile("PlayerOne");
        var custom = new GameProfile(UUID.randomUUID(), offline.name());
        assert TNSkins.eligible(offline, false);
        assert !TNSkins.eligible(custom, false);
        assert TNSkins.eligible(custom, true);
        assert !TNSkins.eligible(UUIDUtil.createOfflineProfile("bad name"), false);

        if (args.length == 0) return;
        var discovery = MinecraftServicesDiscoveryService.create(Proxy.NO_PROXY, "26.4");
        var services = Services.create(discovery, new File("."));
        var remote = TNSkins.resolve(services, args[0], null).orElseThrow();
        var local = TNSkins.resolve(services, args[0], remote.id()).orElseThrow();
        assert local.id().equals(remote.id());
        assert TNSkins.resolve(services, "OtherName", remote.id()).isEmpty();
        System.out.println("Signed skin resolved for both local and offline profiles");
        System.exit(0);
    }
}
