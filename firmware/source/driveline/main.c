/**
 * @file main.c
 * @brief "Driveline" (27.1) node source code
 *
 * @author Irving Wang (irvingw@purdue.edu)
 * @author Anya Pokrovskaya (apokrovs@purdue.edu)
 */

/* System Includes */
#include "can_library/generated/DRIVELINE.h"
#include "can_library/generated/can_version.h"
#include "bootloader/bootloader_common.h"
#include "rtos/rtos.h"
#include "heartbeat/heartbeat.h"
#include "phal_G4/adc/adc.h"
#include "phal_G4/gpio/gpio.h"
#include "phal_G4/rcc/rcc.h"
#include "phal_G4/pin_defs/g474ret6.h"
#include "utils/countof.h"
#include "watchdog/watchdog.h"

/* Module Includes */
#include "config.h"
#include "pin_defs.h"

static constexpr float ADC_MAX        = 4095.0f;
static constexpr float ADC_VREF       = 3.3f;
static constexpr float ADC_TO_VOLTS   = ADC_VREF / ADC_MAX;
static constexpr float DIV_2_3_GAIN   = 1.5f;                       // 1k top / 2k bottom
static constexpr float RAIL_24V_GAIN  = (47.0f + 3.4f) / 3.4f;      // 47k top / 3.4k bottom

/* PER HAL Initialization Structures */
PHAL_GPIO_InitConfig_t gpio_config[] = {
    // Status LEDs
    PHAL_GPIO_INIT_OUTPUT(HEARTBEAT_LED_PORT, HEARTBEAT_LED_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(ERROR_LED_PORT, ERROR_LED_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CONNECTION_LED_PORT, CONNECTION_LED_PIN, GPIO_OUTPUT_LOW_SPEED),

    // Board ID strap (external 10k pull-up; LOW = Rear, HIGH = Front)
    PHAL_GPIO_INIT_INPUT(BOARD_ID_REAR_PORT, BOARD_ID_REAR_PIN, GPIO_INPUT_OPEN_DRAIN),

    // SCAN
    PHAL_PIN_DEFS_FDCAN1_RX_PA11,
    PHAL_PIN_DEFS_FDCAN1_TX_PA12,

    // Shock Pots
    PHAL_GPIO_INIT_ANALOG(SHOCKPOT_LEFT_GPIO_PORT, SHOCKPOT_LEFT_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(SHOCKPOT_RIGHT_GPIO_PORT, SHOCKPOT_RIGHT_GPIO_PIN),

    // Water Temps
    PHAL_GPIO_INIT_ANALOG(WATER_TEMP1_GPIO_PORT, WATER_TEMP1_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(WATER_TEMP2_GPIO_PORT, WATER_TEMP2_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(WATER_TEMP3_GPIO_PORT, WATER_TEMP3_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(WATER_TEMP4_GPIO_PORT, WATER_TEMP4_GPIO_PIN),

    // Auxiliary Analog Inputs
    PHAL_GPIO_INIT_ANALOG(AMB_TEMP_GPIO_PORT, AMB_TEMP_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(ANALOG1_GPIO_PORT, ANALOG1_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(BRAKE_TEMP_GPIO_PORT, BRAKE_TEMP_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(RAIL_24V_VS_GPIO_PORT, RAIL_24V_VS_GPIO_PIN),
};

/* ADC Configuration */
// Note: raw_adc*_values structs are circular-DMA destinations, so member order
// must exactly match each ADC's channels[] array.

// ADC 1
static const PHAL_ADC_ChannelConfig_t adc1_channels[] = {
    {.channel = WATER_TEMP4_ADC_CHNL},
    {.channel = SHOCKPOT_LEFT_ADC_CHNL},
};
static const PHAL_ADC_Config_t adc1_config = {
    .instance      = ADC1,
    .channels      = adc1_channels,
    .channel_count = sizeof(adc1_channels) / sizeof(adc1_channels[0]),
};
typedef struct {
    uint16_t water_temp4;
    uint16_t shock_l;
} raw_adc1_values_t;
volatile raw_adc1_values_t raw_adc1_values;
static PHAL_ADC_Handle_t adc1_handle;

// ADC 2
static const PHAL_ADC_ChannelConfig_t adc2_channels[] = {
    {.channel = WATER_TEMP1_ADC_CHNL},
    {.channel = WATER_TEMP2_ADC_CHNL},
    {.channel = WATER_TEMP3_ADC_CHNL},
    {.channel = AMB_TEMP_ADC_CHNL},
    {.channel = ANALOG1_ADC_CHNL},
    {.channel = BRAKE_TEMP_ADC_CHNL},
    {.channel = RAIL_24V_VS_ADC_CHNL},
};
static const PHAL_ADC_Config_t adc2_config = {
    .instance      = ADC2,
    .channels      = adc2_channels,
    .channel_count = sizeof(adc2_channels) / sizeof(adc2_channels[0]),
};
typedef struct {
    uint16_t water_temp1;
    uint16_t water_temp2;
    uint16_t water_temp3;
    uint16_t amb_temp;
    uint16_t analog1;
    uint16_t brake_temp;
    uint16_t rail_24v_vs;
} raw_adc2_values_t;
volatile raw_adc2_values_t raw_adc2_values;
static PHAL_ADC_Handle_t adc2_handle;

// ADC 3
static const PHAL_ADC_ChannelConfig_t adc3_channels[] = {
    {.channel = SHOCKPOT_RIGHT_ADC_CHNL},
};
static const PHAL_ADC_Config_t adc3_config = {
    .instance      = ADC3,
    .channels      = adc3_channels,
    .channel_count = sizeof(adc3_channels) / sizeof(adc3_channels[0]),
};
typedef struct {
    uint16_t shock_r;
} raw_adc3_values_t;
volatile raw_adc3_values_t raw_adc3_values;
static PHAL_ADC_Handle_t adc3_handle;

extern void HardFault_Handler();
void shockpots_periodic();
void water_temps_periodic();
void analog_periodic();
void report_telemetry_02hz();

DEFINE_CAN_TASKS();
RTOS_DEFINE_TASK(shockpots_periodic, FRONT_SHOCKPOTS_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_512);
RTOS_DEFINE_TASK(water_temps_periodic, FRONT_WATER_TEMPS_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_512);
RTOS_DEFINE_TASK(analog_periodic, FRONT_DRIVELINE_ANALOG_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_512);
RTOS_DEFINE_TASK(report_telemetry_02hz, FRONT_DRIVELINE_VERSION_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
DEFINE_WATCHDOG_TASK();
DEFINE_HEARTBEAT_TASK(nullptr);

int main(void) {
    // Hardware Initialization
    PHAL_RCC_init(PHAL_RCC_HSE_16MHZ);

    WDG_init();
    if (!PHAL_GPIO_init(gpio_config, countof(gpio_config))) {
        HardFault_Handler();
    }
    if (!PHAL_ADC_init(&adc1_handle, &adc1_config)
        || !PHAL_ADC_init(&adc2_handle, &adc2_config)
        || !PHAL_ADC_init(&adc3_handle, &adc3_config)) {
        HardFault_Handler();
    }
    if (!PHAL_ADC_readDMA(&adc1_handle, (uint16_t *)&raw_adc1_values, countof(adc1_channels))
        || !PHAL_ADC_readDMA(&adc2_handle, (uint16_t *)&raw_adc2_values, countof(adc2_channels))
        || !PHAL_ADC_readDMA(&adc3_handle, (uint16_t *)&raw_adc3_values, countof(adc3_channels))) {
        HardFault_Handler();
    }

    CAN_init();

    // Software Initialization
    START_CAN_TASKS();
    SEND_INIT(WDG_get_CSR());
    RTOS_START_TASK(shockpots_periodic);
    RTOS_START_TASK(water_temps_periodic);
    RTOS_START_TASK(analog_periodic);
    RTOS_START_TASK(report_telemetry_02hz);
    START_WATCHDOG_TASK();
    START_HEARTBEAT_TASK();

    vTaskStartScheduler();

    return 0;
}

static_assert(FRONT_DRIVELINE_VERSION_PERIOD_MS == 5000U);
static_assert(REAR_DRIVELINE_VERSION_PERIOD_MS == 5000U);
static_assert(FRONT_DRIVELINE_CAN_OVERFLOW_PERIOD_MS == 5000U);
static_assert(REAR_DRIVELINE_CAN_OVERFLOW_PERIOD_MS == 5000U);
static_assert(FRONT_DRIVELINE_CAN_TEC_PERIOD_MS == 5000U);
static_assert(REAR_DRIVELINE_CAN_TEC_PERIOD_MS == 5000U);
void report_telemetry_02hz() {
    SEND_VERSION(FIRMWARE_GIT_HASH, BL_getGitHash(), APPLICATION_BOOTLOADABLE);

    SEND_CAN_OVERFLOW(can_stats.rx_overflow, can_stats.tx_overflow);
    SEND_CAN_TEC(
        0,                                // VCAN
        0,                                // MCAN
        0,                                // CCAN
        PHAL_FDCAN_txErrorCounter(FDCAN1) // SCAN
    );
}

// globals for GDB
uint16_t left_length_scaled = 0;
uint16_t right_length_scaled = 0;
void shockpots_periodic() {
    static_assert(FRONT_SHOCKPOTS_LAYOUT_HASH == REAR_SHOCKPOTS_LAYOUT_HASH, "Shockpot messages should be the same");
    static constexpr float SENSOR_SUPPLY_V = 5.0f;
    static constexpr float STROKE_MM       = 75.0f;
    static constexpr float FIXED_LENGTH_MM = 120.0f + 25.0f; // 120mm shock body + 25mm head

    // 5V shockpot through 1k/2k (2/3) divider; 5V = fully compressed, 0V = fully extended
    float left_norm  = (raw_adc1_values.shock_l * ADC_TO_VOLTS * DIV_2_3_GAIN) / SENSOR_SUPPLY_V;
    float right_norm = (raw_adc3_values.shock_r * ADC_TO_VOLTS * DIV_2_3_GAIN) / SENSOR_SUPPLY_V;
    if (left_norm > 1.0f) {
        left_norm = 1.0f;
    }
    if (right_norm > 1.0f) {
        right_norm = 1.0f;
    }

    float left_length  = ((1.0f - left_norm) * STROKE_MM) + FIXED_LENGTH_MM;
    float right_length = ((1.0f - right_norm) * STROKE_MM) + FIXED_LENGTH_MM;

    left_length_scaled  = (uint16_t)(left_length * PACK_COEFF_FRONT_SHOCKPOTS_LEFT);
    right_length_scaled = (uint16_t)(right_length * PACK_COEFF_FRONT_SHOCKPOTS_RIGHT);

    SEND_SHOCKPOTS(left_length_scaled, right_length_scaled);
}

void water_temps_periodic() {
    static_assert(FRONT_WATER_TEMPS_LAYOUT_HASH == REAR_WATER_TEMPS_LAYOUT_HASH, "Water temp messages should be the same");

    uint16_t temp1_mv = (uint16_t)(raw_adc2_values.water_temp1 * ADC_TO_VOLTS * PACK_COEFF_FRONT_WATER_TEMPS_TEMP1);
    uint16_t temp2_mv = (uint16_t)(raw_adc2_values.water_temp2 * ADC_TO_VOLTS * PACK_COEFF_FRONT_WATER_TEMPS_TEMP2);
    uint16_t temp3_mv = (uint16_t)(raw_adc2_values.water_temp3 * ADC_TO_VOLTS * PACK_COEFF_FRONT_WATER_TEMPS_TEMP3);
    uint16_t temp4_mv = (uint16_t)(raw_adc1_values.water_temp4 * ADC_TO_VOLTS * PACK_COEFF_FRONT_WATER_TEMPS_TEMP4);

    SEND_WATER_TEMPS(temp1_mv, temp2_mv, temp3_mv, temp4_mv);
}

void analog_periodic() {
    static_assert(FRONT_DRIVELINE_ANALOG_LAYOUT_HASH == REAR_DRIVELINE_ANALOG_LAYOUT_HASH, "Analog messages should be the same");

    float brake_v   = raw_adc2_values.brake_temp * ADC_TO_VOLTS * DIV_2_3_GAIN;
    float amb_v     = raw_adc2_values.amb_temp * ADC_TO_VOLTS;
    float analog1_v = raw_adc2_values.analog1 * ADC_TO_VOLTS;
    float rail_24v  = raw_adc2_values.rail_24v_vs * ADC_TO_VOLTS * RAIL_24V_GAIN;

    uint16_t brake_scaled   = (uint16_t)(brake_v * PACK_COEFF_FRONT_DRIVELINE_ANALOG_BRAKE_TEMP);
    uint16_t amb_scaled     = (uint16_t)(amb_v * PACK_COEFF_FRONT_DRIVELINE_ANALOG_AMB_TEMP);
    uint16_t analog1_scaled = (uint16_t)(analog1_v * PACK_COEFF_FRONT_DRIVELINE_ANALOG_ANALOG1);
    uint16_t rail_scaled    = (uint16_t)(rail_24v * PACK_COEFF_FRONT_DRIVELINE_ANALOG_V24_RAIL);

    SEND_ANALOG(brake_scaled, amb_scaled, analog1_scaled, rail_scaled);
}

void HardFault_Handler() {
    __disable_irq();
    SysTick->CTRL = 0;
    ERROR_LED_PORT->BSRR = (1U << ERROR_LED_PIN);
    while (1) {
        __asm__("NOP"); // spin
    }
}
