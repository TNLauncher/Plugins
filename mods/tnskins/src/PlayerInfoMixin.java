package fun.tnlauncher.skins.mixin;

import com.mojang.authlib.GameProfile;
import fun.tnlauncher.skins.TNSkins;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.world.entity.player.PlayerSkin;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(PlayerInfo.class)
abstract class PlayerInfoMixin {
    @Inject(method = "createSkinLookup", at = @At("RETURN"), cancellable = true)
    private static void tnskins$lookup(GameProfile profile, CallbackInfoReturnable<Supplier<PlayerSkin>> cir) {
        Minecraft client = Minecraft.getInstance();
        if (client.isMultiplayerServer()) {
            cir.setReturnValue(TNSkins.lookup(client, profile, cir.getReturnValue()));
        }
    }
}
