
#ifndef PER_BOOTLOADER_NODE_DEFS_H
#define PER_BOOTLOADER_NODE_DEFS_H

#include <stdint.h>

#include "can_library/generated/VCAN.h"
#include "can_library/generated/SCAN.h"
#include "phal_G4/fdcan/fdcan.h"
#include "phal_G4/gpio/gpio.h"
#include "phal_G4/pin_defs/g474ret6.h"

/**
 * @brief All board-specific details needed by the bootloader transport.
 *
 * IDs are kept as raw CAN IDs; is_extended_id determines whether they are
 * placed in the standard or extended field of a FDCAN frame. GPIO entries
 * are values rather than pointers so every entry can be initialized in the
 * same table without transport-specific code in bootloader.c.
 */
typedef struct {
    FDCAN_GlobalTypeDef *peripheral;
    PHAL_FDCAN_BaudRate_t baud_rate;
    PHAL_GPIO_InitConfig_t rx_gpio;
    PHAL_GPIO_InitConfig_t tx_gpio;
    bool is_extended_id;
    uint32_t start_id;
    uint32_t crc_id;
    uint32_t jump_id;
    uint32_t data_id;
    uint32_t response_id;
    uint8_t response_dlc;
    uint32_t info_id;
    uint8_t info_dlc;
    bootloader_target_id_t target_id;
} BLTransportConfig_t;

/**
* @brief Board-specific details required for LED usage during bootloader
*
* Port and pin definitions are stored in the same format (port, pin)
* as they are in the configurations for these boards.
*/
typedef struct {
    GPIO_TypeDef *heartbeat_port;
    uint8_t heartbeat_pin;
    GPIO_TypeDef *connection_port;
    uint8_t connection_pin;
    GPIO_TypeDef *error_port;
    uint8_t error_pin;
} BLLEDConfig_t;

#define APP_MAIN_MODULE     1
#define APP_DASHBOARD       2
#define APP_A_BOX           3
#define APP_TORQUE_VECTOR   4
#define APP_FRONT_DRIVELINE 5
#define APP_REAR_DRIVELINE  6
#define APP_PDU             7

#if (APP_ID == APP_MAIN_MODULE)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_MAIN_MODULE
/* VCAN: FDCAN1 on PA11/PA12. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN1, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN1_RX_PA11, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN1_TX_PA12, \
        .is_extended_id = false, \
        .start_id = BL_MAIN_MODULE_START_MSG_ID, \
        .crc_id = BL_MAIN_MODULE_CRC_MSG_ID, \
        .jump_id = BL_MAIN_MODULE_JUMP_MSG_ID, \
        .data_id = BL_MAIN_MODULE_DATA_MSG_ID, \
        .response_id = BL_MAIN_MODULE_RESP_MSG_ID, \
        .response_dlc = BL_MAIN_MODULE_RESP_DLC, \
        .info_id = BL_MAIN_MODULE_INFO_MSG_ID, \
        .info_dlc = BL_MAIN_MODULE_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOC, \
        .heartbeat_pin = 7, \
        .connection_port = GPIOC, \
        .connection_pin = 8, \
        .error_port = GPIOC, \
        .error_pin = 9, \
    }
#elif (APP_ID == APP_DASHBOARD)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_DASHBOARD
/* VCAN: FDCAN1 on PA11/PA12. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN1, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN1_RX_PA11, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN1_TX_PA12, \
        .is_extended_id = false, \
        .start_id = BL_DASHBOARD_START_MSG_ID, \
        .crc_id = BL_DASHBOARD_CRC_MSG_ID, \
        .jump_id = BL_DASHBOARD_JUMP_MSG_ID, \
        .data_id = BL_DASHBOARD_DATA_MSG_ID, \
        .response_id = BL_DASHBOARD_RESP_MSG_ID, \
        .response_dlc = BL_DASHBOARD_RESP_DLC, \
        .info_id = BL_DASHBOARD_INFO_MSG_ID, \
        .info_dlc = BL_DASHBOARD_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOC, \
        .heartbeat_pin = 7, \
        .connection_port = GPIOC, \
        .connection_pin = 9, \
        .error_port = GPIOC, \
        .error_pin = 8, \
    }
#elif (APP_ID == APP_A_BOX)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_A_BOX
/* VCAN: FDCAN1 on PA11/PA12. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN1, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN1_RX_PA11, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN1_TX_PA12, \
        .is_extended_id = false, \
        .start_id = BL_A_BOX_START_MSG_ID, \
        .crc_id = BL_A_BOX_CRC_MSG_ID, \
        .jump_id = BL_A_BOX_JUMP_MSG_ID, \
        .data_id = BL_A_BOX_DATA_MSG_ID, \
        .response_id = BL_A_BOX_RESP_MSG_ID, \
        .response_dlc = BL_A_BOX_RESP_DLC, \
        .info_id = BL_A_BOX_INFO_MSG_ID, \
        .info_dlc = BL_A_BOX_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOC, \
        .heartbeat_pin = 9, \
        .connection_port = GPIOC, \
        .connection_pin = 7, \
        .error_port = GPIOC, \
        .error_pin = 8, \
    }
#elif (APP_ID == APP_TORQUE_VECTOR)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_TORQUE_VECTOR
/* VCAN: FDCAN2 on PB12/PB13. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN2, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN2_RX_PB12, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN2_TX_PB13, \
        .is_extended_id = false, \
        .start_id = BL_TORQUE_VECTOR_START_MSG_ID, \
        .crc_id = BL_TORQUE_VECTOR_CRC_MSG_ID, \
        .jump_id = BL_TORQUE_VECTOR_JUMP_MSG_ID, \
        .data_id = BL_TORQUE_VECTOR_DATA_MSG_ID, \
        .response_id = BL_TORQUE_VECTOR_RESP_MSG_ID, \
        .response_dlc = BL_TORQUE_VECTOR_RESP_DLC, \
        .info_id = BL_TORQUE_VECTOR_INFO_MSG_ID, \
        .info_dlc = BL_TORQUE_VECTOR_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOB, \
        .heartbeat_pin = 4, \
        .connection_port = GPIOB, \
        .connection_pin = 3, \
        .error_port = GPIOA, \
        .error_pin = 15, \
    }
#elif (APP_ID == APP_FRONT_DRIVELINE)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_FRONT_DRIVELINE
/* SCAN: FDCAN1 on PA11/PA12. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN1, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN1_RX_PA11, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN1_TX_PA12, \
        .is_extended_id = false, \
        .start_id = BL_FRONT_DRIVELINE_START_MSG_ID, \
        .crc_id = BL_FRONT_DRIVELINE_CRC_MSG_ID, \
        .jump_id = BL_FRONT_DRIVELINE_JUMP_MSG_ID, \
        .data_id = BL_FRONT_DRIVELINE_DATA_MSG_ID, \
        .response_id = BL_FRONT_DRIVELINE_RESP_MSG_ID, \
        .response_dlc = BL_FRONT_DRIVELINE_RESP_DLC, \
        .info_id = BL_FRONT_DRIVELINE_INFO_MSG_ID, \
        .info_dlc = BL_FRONT_DRIVELINE_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOA, \
        .heartbeat_pin = 15, \
        .connection_port = GPIOB, \
        .connection_pin = 3, \
        .error_port = GPIOB, \
        .error_pin = 4, \
    }
#elif (APP_ID == APP_REAR_DRIVELINE)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_REAR_DRIVELINE
/* SCAN: FDCAN1 on PA11/PA12. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN1, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN1_RX_PA11, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN1_TX_PA12, \
        .is_extended_id = false, \
        .start_id = BL_REAR_DRIVELINE_START_MSG_ID, \
        .crc_id = BL_REAR_DRIVELINE_CRC_MSG_ID, \
        .jump_id = BL_REAR_DRIVELINE_JUMP_MSG_ID, \
        .data_id = BL_REAR_DRIVELINE_DATA_MSG_ID, \
        .response_id = BL_REAR_DRIVELINE_RESP_MSG_ID, \
        .response_dlc = BL_REAR_DRIVELINE_RESP_DLC, \
        .info_id = BL_REAR_DRIVELINE_INFO_MSG_ID, \
        .info_dlc = BL_REAR_DRIVELINE_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOA, \
        .heartbeat_pin = 15, \
        .connection_port = GPIOB, \
        .connection_pin = 3, \
        .error_port = GPIOB, \
        .error_pin = 4, \
    }
#elif (APP_ID == APP_PDU)
#define BL_TARGET_ID BOOTLOADER_TARGET_ID_PDU
/* VCAN: FDCAN1 on PA11/PA12. */
#define BL_TRANSPORT_CONFIG \
    { \
        .peripheral = FDCAN1, \
        .baud_rate = FDCAN_BAUD_500K, \
        .rx_gpio = PHAL_PIN_DEFS_FDCAN1_RX_PA11, \
        .tx_gpio = PHAL_PIN_DEFS_FDCAN1_TX_PA12, \
        .is_extended_id = false, \
        .start_id = BL_PDU_START_MSG_ID, \
        .crc_id = BL_PDU_CRC_MSG_ID, \
        .jump_id = BL_PDU_JUMP_MSG_ID, \
        .data_id = BL_PDU_DATA_MSG_ID, \
        .response_id = BL_PDU_RESP_MSG_ID, \
        .response_dlc = BL_PDU_RESP_DLC, \
        .info_id = BL_PDU_INFO_MSG_ID, \
        .info_dlc = BL_PDU_INFO_DLC, \
        .target_id = BL_TARGET_ID, \
    }
#define BL_LED_CONFIG \
    { \
        .heartbeat_port = GPIOC, \
        .heartbeat_pin = 15, \
        .connection_port = GPIOC, \
        .connection_pin = 14, \
        .error_port = GPIOC, \
        .error_pin = 13, \
    }
#else
#error "APP_ID is missing or is not a supported G4 bootloader node"
#endif

static const BLTransportConfig_t bl_transport = BL_TRANSPORT_CONFIG;
static const BLLEDConfig_t bl_LED = BL_LED_CONFIG;

#endif
