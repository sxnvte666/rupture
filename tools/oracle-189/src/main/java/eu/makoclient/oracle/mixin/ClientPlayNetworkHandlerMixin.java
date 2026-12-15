package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Oracle;
import net.minecraft.client.network.ClientPlayNetworkHandler;
import net.minecraft.network.Packet;
import net.minecraft.network.packet.s2c.play.BlockUpdateS2CPacket;
import net.minecraft.network.packet.s2c.play.ChatMessageS2CPacket;
import net.minecraft.network.packet.s2c.play.ChunkDeltaUpdateS2CPacket;
import net.minecraft.network.packet.s2c.play.CloseScreenS2CPacket;
import net.minecraft.network.packet.s2c.play.ConfirmGuiActionS2CPacket;
import net.minecraft.network.packet.s2c.play.EntitiesDestroyS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityAnimationS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityAttachS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityAttributesS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityPositionS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityStatusEffectS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityTrackerUpdateS2CPacket;
import net.minecraft.network.packet.s2c.play.GameStateChangeS2CPacket;
import net.minecraft.network.packet.s2c.play.PlayerAbilitiesS2CPacket;
import net.minecraft.network.packet.s2c.play.PlayerPositionLookS2CPacket;
import net.minecraft.network.packet.s2c.play.RemoveEntityStatusEffectS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityS2CPacket;
import net.minecraft.network.packet.s2c.play.EntitySpawnS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityStatusS2CPacket;
import net.minecraft.network.packet.s2c.play.ExplosionS2CPacket;
import net.minecraft.network.packet.s2c.play.EntityVelocityUpdateS2CPacket;
import net.minecraft.network.packet.s2c.play.HealthUpdateS2CPacket;
import net.minecraft.network.packet.s2c.play.InventoryS2CPacket;
import net.minecraft.network.packet.s2c.play.OpenScreenS2CPacket;
import net.minecraft.network.packet.s2c.play.PlaySoundIdS2CPacket;
import net.minecraft.network.packet.s2c.play.PlayerRespawnS2CPacket;
import net.minecraft.network.packet.s2c.play.ScreenHandlerPropertyUpdateS2CPacket;
import net.minecraft.network.packet.s2c.play.ScreenHandlerSlotUpdateS2CPacket;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(ClientPlayNetworkHandler.class)
public abstract class ClientPlayNetworkHandlerMixin {
	@Inject(method = "onChatMessage", at = @At("HEAD"))
	private void makoOracleChat(ChatMessageS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedChat(packet);
	}

	@Inject(method = "sendPacket", at = @At("HEAD"))
	private void makoOracleSent(Packet<?> packet, CallbackInfo ci) {
		Oracle.get().sent(packet);
	}

	@Inject(method = "onScreenHandlerSlotUpdate", at = @At("HEAD"))
	private void makoOracleSlot(ScreenHandlerSlotUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedSlot(packet);
	}

	@Inject(method = "onEntityStatus", at = @At("HEAD"))
	private void makoOracleStatus(EntityStatusS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedStatus(packet);
	}

	@Inject(method = "onExplosion", at = @At("HEAD"))
	private void makoOracleExplosion(ExplosionS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedExplosion(packet);
	}

	@Inject(method = "onVelocityUpdate", at = @At("HEAD"))
	private void makoOracleVelocity(EntityVelocityUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedVelocity(packet);
		Oracle.get().receivedEntity(0x12, packet);
	}

	@Inject(method = "onPlaySound", at = @At("HEAD"))
	private void makoOracleSoundStart(PlaySoundIdS2CPacket packet, CallbackInfo ci) {
		Oracle.get().soundPacket(true);
	}

	@Inject(method = "onPlaySound", at = @At("RETURN"))
	private void makoOracleSoundEnd(PlaySoundIdS2CPacket packet, CallbackInfo ci) {
		Oracle.get().soundPacket(false);
	}

	@Inject(method = "onHealthUpdate", at = @At("HEAD"))
	private void makoOracleHealth(HealthUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedHealth(packet);
	}

	@Inject(method = "onInventory", at = @At("HEAD"))
	private void makoOracleItems(InventoryS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedItems(packet);
	}

	@Inject(method = "onOpenScreen", at = @At("HEAD"))
	private void makoOracleOpen(OpenScreenS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedOpen(packet);
	}

	@Inject(method = "onCloseScreen", at = @At("HEAD"))
	private void makoOracleClose(CloseScreenS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedClose(packet);
	}

	@Inject(method = "onGuiActionConfirm", at = @At("HEAD"))
	private void makoOracleConfirm(ConfirmGuiActionS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedConfirm(packet);
	}

	@Inject(method = "onScreenHandlerPropertyUpdate", at = @At("HEAD"))
	private void makoOracleProperty(ScreenHandlerPropertyUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedProperty(packet);
	}

	@Inject(method = "onBlockUpdate", at = @At("HEAD"))
	private void makoOracleBlockUpdate(BlockUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedBlockUpdate(packet);
	}

	@Inject(method = "onChunkDeltaUpdate", at = @At("HEAD"))
	private void makoOracleChunkDelta(ChunkDeltaUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedChunkDelta(packet);
	}

	@Inject(method = "onEntitySpawn", at = @At("HEAD"))
	private void makoOracleObjectSpawn(EntitySpawnS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedEntity(0x0E, packet);
	}

	@Inject(method = "onEntitiesDestroy", at = @At("HEAD"))
	private void makoOracleDestroy(EntitiesDestroyS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedEntity(0x13, packet);
	}

	@Inject(method = "onEntityUpdate", at = @At("HEAD"))
	private void makoOracleEntityMove(EntityS2CPacket packet, CallbackInfo ci) {
		int id = 0x14;
		if (packet instanceof EntityS2CPacket.MoveRelative) {
			id = 0x15;
		} else if (packet instanceof EntityS2CPacket.Rotate) {
			id = 0x16;
		} else if (packet instanceof EntityS2CPacket.RotateAndMoveRelative) {
			id = 0x17;
		}
		Oracle.get().receivedEntity(id, packet);
	}

	@Inject(method = "onEntityPosition", at = @At("HEAD"))
	private void makoOracleEntityPosition(EntityPositionS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedEntity(0x18, packet);
	}

	@Inject(method = "onEntityPotionEffect", at = @At("HEAD"))
	private void makoOracleEffect(EntityStatusEffectS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x1D, packet);
	}

	@Inject(method = "onRemoveEntityEffect", at = @At("HEAD"))
	private void makoOracleRemoveEffect(RemoveEntityStatusEffectS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x1E, packet);
	}

	@Inject(method = "onPlayerAbilities", at = @At("HEAD"))
	private void makoOracleAbilities(PlayerAbilitiesS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x39, packet);
	}

	@Inject(method = "onPlayerRespawn", at = @At("HEAD"))
	private void makoOracleRespawn(PlayerRespawnS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x07, packet);
	}

	@Inject(method = "onEntityAttributes", at = @At("HEAD"))
	private void makoOracleAttributes(EntityAttributesS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x20, packet);
	}

	@Inject(method = "onEntityAnimation", at = @At("HEAD"))
	private void makoOracleAnimation(EntityAnimationS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x0B, packet);
	}

	@Inject(method = "onEntityAttach", at = @At("HEAD"))
	private void makoOracleAttach(EntityAttachS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedAttach(packet);
	}

	@Inject(method = "onEntityAttach", at = @At("RETURN"))
	private void makoOracleAfterAttach(EntityAttachS2CPacket packet, CallbackInfo ci) {
		Oracle.get().afterAttach();
	}

	@Inject(method = "onGameStateChange", at = @At("HEAD"))
	private void makoOracleGameState(GameStateChangeS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x2B, packet);
	}

	@Inject(method = "onPlayerPositionLook", at = @At("HEAD"))
	private void makoOracleTeleport(PlayerPositionLookS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x08, packet);
	}

	@Inject(method = "onPlayerPositionLook", at = @At("RETURN"))
	private void makoOracleAfterTeleport(PlayerPositionLookS2CPacket packet, CallbackInfo ci) {
		Oracle.get().afterTeleport();
	}

	@Inject(method = "onEntityTrackerUpdate", at = @At("HEAD"))
	private void makoOracleTracker(EntityTrackerUpdateS2CPacket packet, CallbackInfo ci) {
		Oracle.get().receivedWire(0x1C, packet);
	}
}
