
#ifndef PER_G4_BOOTLOADER_H
#define PER_G4_BOOTLOADER_H


/** Bound the post-READY startup handshake before normal application launch. */
#define BL_STARTUP_WINDOW_MS 500U

/**
 * Abort an active update and resume telemetry if the host stops sending frames.
 * Must exceed DaqApp's CRC retry window (BOOT_TIMEOUT 5 s * (MAX_RETRIES + 1))
 * so a lost CRC frame can still be retried.
 */
#define BL_UPDATE_TIMEOUT_MS 30000U

/**
 * @brief Configure the node-specific transport and announce readiness.
 *
 * The system clock must be configured before this function is called.
 */
void BL_init(void);

/**
 * @brief Process every frame currently queued by the FDCAN receive interrupt.
 *
 * Call repeatedly from main context. This function is the sole queue consumer
 * and owns all flash and CRC work; the receive ISR only copies matching frames
 * into the bounded software queue.
 */
void BL_poll(void);

/**
 * @brief Validate the committed image and transfer control to it.
 *
 * Metadata, vector-table values, and application CRC are checked before VTOR
 * and MSP are changed.
 *
 * @return false when validation fails or the application reset handler returns.
 */
bool BL_checkAndBoot(void);

#endif
