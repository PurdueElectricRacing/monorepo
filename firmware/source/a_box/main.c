/**
 * @file main.c
 * @brief "Abox" node source code
 *
 * @author Irving Wang (irvingw@purdue.edu)
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#include "main.h"

/* System Includes */
#include "fault_library/faults_common.h"
#include "can_library/generated/A_BOX.h"
#include "heartbeat/heartbeat.h"
#include "phal_G4/adc/adc.h"
#include "phal_G4/gpio/gpio.h"
#include "phal_G4/pin_defs/g474ret6.h"
#include "phal_G4/rcc/rcc.h"
#include "rtos/rtos.h"
#include "utils/clamp.h"
#include "utils/countof.h"
#include "watchdog/watchdog.h"
#include "diagnostics/diagnostics.h"

/* Module Includes */
#include "adbms.h"
#include "charging_fsm.h"
#include "hv_soc.h"
#include "imd.h"
#include "telemetry.h"

static PHAL_DMA_Handle_t spi1_rx_dma = {
    .wiring = &SPI1_RX_DMA_WIRING,
    .params = {
        .priority  = DMA_PRIORITY_HIGH,
        .mode      = DMA_MODE_NORMAL,
        .mem_inc   = true,
        .tx_isr_en = true,
    },
};

static PHAL_DMA_Handle_t spi1_tx_dma = {
    .wiring = &SPI1_TX_DMA_WIRING,
    .params = {
        .priority  = DMA_PRIORITY_HIGH,
        .mode      = DMA_MODE_NORMAL,
        .mem_inc   = true,
        .tx_isr_en = true,
    },
};

SPI_InitConfig_t bms_spi_ccw_config = {
    .data_len      = 8,
    .nss_sw        = false, // BMS drive CS pin manually to ensure correct timing
    .nss_gpio_port = SPI1_CS_PORT,
    .nss_gpio_pin  = SPI1_CS_PIN,
    .rx_dma        = &spi1_rx_dma,
    .tx_dma        = &spi1_tx_dma,
    .periph        = SPI1,
    .cpol = SPI_CPOL_IDLE_LOW,
    .cpha = SPI_CPHA_FIRST_EDGE,
    .data_rate     = 500'000, // 500 kHz SPI clock for ADBMS6380
};

static PHAL_DMA_Handle_t spi2_rx_dma = {
    .wiring = &SPI2_RX_DMA_WIRING,
    .params = {
        .priority  = DMA_PRIORITY_HIGH,
        .mode      = DMA_MODE_NORMAL,
        .mem_inc   = true,
        .tx_isr_en = true,
    },
};

static PHAL_DMA_Handle_t spi2_tx_dma = {
    .wiring = &SPI2_TX_DMA_WIRING,
    .params = {
        .priority  = DMA_PRIORITY_HIGH,
        .mode      = DMA_MODE_NORMAL,
        .mem_inc   = true,
        .tx_isr_en = true,
    },
};

SPI_InitConfig_t bms_spi_cw_config = {
    .data_len      = 8,
    .nss_sw        = false, // BMS drive CS pin manually to ensure correct timing
    .nss_gpio_port = SPI2_CS_PORT,
    .nss_gpio_pin  = SPI2_CS_PIN,
    .rx_dma        = &spi2_rx_dma,
    .tx_dma        = &spi2_tx_dma,
    .periph        = SPI2,
    .cpol          = SPI_CPOL_IDLE_LOW,
    .cpha          = SPI_CPHA_FIRST_EDGE,
    .data_rate     = 500'000, // 500 kHz SPI clock for ADBMS6380
};

static const PHAL_ADC_InitConfig_t adc_config[] = {
    PHAL_ADC_INIT(ISENSE_ADC_PERIPH, ISENSE_ADC_CHANNEL),
    PHAL_ADC_INIT(VBATT_ADC_PERIPH, VBATT_ADC_CHANNEL),
};



/* PER HAL Initilization Structures */
PHAL_GPIO_InitConfig_t gpio_config[] = {
    // Status LEDs
    PHAL_GPIO_INIT_OUTPUT(HEARTBEAT_LED_PORT, HEARTBEAT_LED_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(ERROR_LED_PORT, ERROR_LED_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CONNECTION_LED_PORT, CONNECTION_LED_PIN, GPIO_OUTPUT_LOW_SPEED),

    // SPI1 for BMS
    PHAL_GPIO_INIT_OUTPUT(SPI1_CS_PORT, SPI1_CS_PIN, GPIO_OUTPUT_ULTRA_SPEED),
    PHAL_PIN_DEFS_SPI1_SCK_PA5,
    PHAL_PIN_DEFS_SPI1_MISO_PA6,
    PHAL_PIN_DEFS_SPI1_MOSI_PA7,

    // SPI2 for BMS
    PHAL_GPIO_INIT_OUTPUT(SPI2_CS_PORT, SPI2_CS_PIN, GPIO_OUTPUT_ULTRA_SPEED),
    PHAL_PIN_DEFS_SPI2_SCK_PB13,
    PHAL_PIN_DEFS_SPI2_MISO_PB14,
    PHAL_PIN_DEFS_SPI2_MOSI_PB15,

    // BMS status LEDs
    PHAL_GPIO_INIT_OUTPUT(BMS_STATUS_IND_1_PORT, BMS_STATUS_IND_1_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(BMS_STATUS_IND_2_PORT, BMS_STATUS_IND_2_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(BMS_STATUS_IND_3_PORT, BMS_STATUS_IND_3_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(BMS_STATUS_IND_4_PORT, BMS_STATUS_IND_4_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(BMS_STATUS_IND_5_PORT, BMS_STATUS_IND_5_PIN, GPIO_OUTPUT_LOW_SPEED),

    // Analog current and voltage sense
    PHAL_GPIO_INIT_ANALOG(ISENSE_GPIO_PORT, ISENSE_GPIO_PIN),
    PHAL_GPIO_INIT_ANALOG(VBATT_GPIO_PORT, VBATT_GPIO_PIN),

    // Input status pins
    PHAL_GPIO_INIT_INPUT(CHARGER_CONNECTED_PORT, CHARGER_CONNECTED_PIN, GPIO_INPUT_OPEN_DRAIN),
    PHAL_GPIO_INIT_INPUT(NOT_PRECHARGE_COMPLETE_PORT, NOT_PRECHARGE_COMPLETE_PIN, GPIO_INPUT_OPEN_DRAIN),
    PHAL_GPIO_INIT_INPUT(IMD_STATUS_PORT, IMD_STATUS_PIN, GPIO_INPUT_OPEN_DRAIN),

    // IMD PWM reading
    PHAL_PIN_DEFS_TIM5_CH2_PC12,

    // BMS SDC control
    PHAL_GPIO_INIT_OUTPUT(BMS_SDC_CTRL_PORT, BMS_SDC_CTRL_PIN, GPIO_OUTPUT_LOW_SPEED),

    // VCAN
    PHAL_PIN_DEFS_FDCAN1_RX_PA11,
    PHAL_PIN_DEFS_FDCAN1_TX_PA12,

    // CCAN
    PHAL_PIN_DEFS_FDCAN2_RX_PB12,
    PHAL_PIN_DEFS_FDCAN2_TX_PB6,

    // SCAN
    PHAL_PIN_DEFS_FDCAN3_RX_PA8,
    PHAL_PIN_DEFS_FDCAN3_TX_PA15,
};

typedef struct {
    GPIO_TypeDef *port;
    uint8_t pin;
} bms_led_t;

static const bms_led_t bms_status_leds[] = {
    {BMS_STATUS_IND_1_PORT, BMS_STATUS_IND_1_PIN},
    {BMS_STATUS_IND_2_PORT, BMS_STATUS_IND_2_PIN},
    {BMS_STATUS_IND_3_PORT, BMS_STATUS_IND_3_PIN},
    {BMS_STATUS_IND_4_PORT, BMS_STATUS_IND_4_PIN},
    {BMS_STATUS_IND_5_PORT, BMS_STATUS_IND_5_PIN},
};
static_assert(sizeof(bms_status_leds) / sizeof(bms_status_leds[0]) == ADBMS_MODULE_COUNT);

adbms_bms_t g_bms = {0};

static constexpr float MIN_V_FOR_BALANCE          = 3.2f;  // hardstop to prevent cell drain
static constexpr float MIN_DELTA_FOR_BALANCE      = 0.05f; // ~3% diff
static constexpr uint32_t BMS_SDC_PRE_BLANKING_MS = 650U; // > 0.56s preset release on SDC27 & Charger27

extern void HardFault_Handler(void);
void bms_task(void);

// Thread Defines
DEFINE_CAN_TASKS();
RTOS_DEFINE_TASK(bms_task, BMS_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_2048);
RTOS_DEFINE_TASK(charging_fsm_periodic, ELCON_COMMAND_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_512);
RTOS_DEFINE_TASK(fault_library_periodic, A_BOX_FAULT_SYNC_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_1024);
RTOS_DEFINE_TASK(hv_soc_periodic, HV_SOC_TASK_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_2048);
RTOS_DEFINE_TASK(report_telemetry_100hz, TELEMETRY_100HZ_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
RTOS_DEFINE_TASK(report_telemetry_8hz, TELEMETRY_8HZ_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
RTOS_DEFINE_TASK(report_telemetry_02hz, TELEMETRY_02HZ_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
RTOS_DEFINE_TASK(imd_periodic, IMD_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
DEFINE_WATCHDOG_TASK();
DEFINE_HEARTBEAT_TASK(nullptr);
DEFINE_DIAGNOSTICS_TASK(CAN_SEND_a_box_diag_task, CAN_SEND_a_box_diag_summary, CAN_SEND_a_box_diag_name);

int main(void) {
    // Hardware Initilization
    PHAL_RCC_init(PHAL_RCC_HSE_16MHZ);

    WDG_init();
    if (!PHAL_GPIO_init(gpio_config, countof(gpio_config))) {
        HardFault_Handler();
    }
    // Hold low (no fault) until SDC/Charger preset clears
    PHAL_GPIO_write(BMS_SDC_CTRL_PORT, BMS_SDC_CTRL_PIN, false);
    imd_init();

    ADBMS_init(&g_bms, &bms_spi_ccw_config, &bms_spi_cw_config);

    if (!PHAL_SPI_init(&bms_spi_ccw_config) || !PHAL_SPI_init(&bms_spi_cw_config)) {
        HardFault_Handler();
    }

    if (!PHAL_ADC_init(adc_config, countof(adc_config))) {
        HardFault_Handler();
    }

    CAN_init();

    hv_soc_init();

    START_CAN_TASKS();
    CAN_SEND_abox_init(WDG_get_CSR());
    RTOS_START_TASK(bms_task);
    RTOS_START_TASK(fault_library_periodic);
    RTOS_START_TASK(hv_soc_periodic);
    RTOS_START_TASK(report_telemetry_100hz);
    RTOS_START_TASK(report_telemetry_8hz);
    RTOS_START_TASK(report_telemetry_02hz);
    RTOS_START_TASK(charging_fsm_periodic);
    RTOS_START_TASK(imd_periodic);
    START_WATCHDOG_TASK();
    START_HEARTBEAT_TASK();
    START_DIAGNOSTICS_TASK();

    vTaskStartScheduler();

    return 0;
}

static void update_bms_status_leds(const adbms_bms_t *bms) {
    for (size_t i = 0U; i < countof(bms_status_leds); i++) {
        bool is_reachable = ADBMS_is_module_reachable(bms, i);
        PHAL_GPIO_write(bms_status_leds[i].port, bms_status_leds[i].pin, is_reachable);
    }
}

static_assert(BMS_VOLTAGES_PERIOD_MS == BMS_PERIOD_MS);
static_assert(BMS_TEMPS_PERIOD_MS == BMS_PERIOD_MS);
static_assert(BMS_STATUS_PERIOD_MS == BMS_PERIOD_MS);
static_assert(BMS_PERIOD_MS > ADBMS6380_ADAX_ALL_CONV_TIME_MS);
void bms_task(void) {
    // IMD
    bool imd_faulted = PHAL_GPIO_read(IMD_STATUS_PORT, IMD_STATUS_PIN) == false;
    update_fault(FAULT_ID_IMD, imd_faulted);

    // ADBMS
    adbms_state_t prev_adbms_state = ADBMS_get_state(&g_bms);
    ADBMS_periodic(&g_bms, MIN_V_FOR_BALANCE, MIN_DELTA_FOR_BALANCE);
    update_bms_status_leds(&g_bms);

    // CAN
    float sum_voltage    = ADBMS_get_sum_voltage(&g_bms);
    float min_voltage    = ADBMS_get_min_voltage(&g_bms);
    float max_voltage    = ADBMS_get_max_voltage(&g_bms);
    float avg_voltage    = ADBMS_get_avg_voltage(&g_bms);
    float min_cell_temp  = ADBMS_get_min_cell_temp(&g_bms);
    float max_cell_temp  = ADBMS_get_max_cell_temp(&g_bms);
    float avg_cell_temp  = ADBMS_get_avg_cell_temp(&g_bms);
    float min_board_temp = ADBMS_get_min_board_temp(&g_bms);
    float max_board_temp = ADBMS_get_max_board_temp(&g_bms);
    float avg_board_temp = ADBMS_get_avg_board_temp(&g_bms);

    uint16_t pack_voltage     = (uint16_t)(sum_voltage * PACK_COEFF_BMS_VOLTAGES_PACK_VOLTAGE);
    uint16_t min_cell_voltage = (uint16_t)(min_voltage * PACK_COEFF_BMS_VOLTAGES_MIN_CELL_VOLTAGE);
    uint16_t max_cell_voltage = (uint16_t)(max_voltage * PACK_COEFF_BMS_VOLTAGES_MAX_CELL_VOLTAGE);
    uint16_t avg_cell_voltage = (uint16_t)(avg_voltage * PACK_COEFF_BMS_VOLTAGES_AVG_CELL_VOLTAGE);
    CAN_SEND_bms_voltages(pack_voltage, min_cell_voltage, max_cell_voltage, avg_cell_voltage);

    uint8_t scaled_min_cell_temp  = (uint8_t)CLAMP(min_cell_temp, 0, UINT8_MAX);
    uint8_t scaled_max_cell_temp  = (uint8_t)CLAMP(max_cell_temp, 0, UINT8_MAX);
    uint8_t scaled_avg_cell_temp  = (uint8_t)CLAMP(avg_cell_temp, 0, UINT8_MAX);
    uint8_t scaled_min_board_temp = (uint8_t)CLAMP(min_board_temp, 0, UINT8_MAX);
    uint8_t scaled_max_board_temp = (uint8_t)CLAMP(max_board_temp, 0, UINT8_MAX);
    uint8_t scaled_avg_board_temp = (uint8_t)CLAMP(avg_board_temp, 0, UINT8_MAX);
    CAN_SEND_bms_temps(
        scaled_min_cell_temp,
        scaled_max_cell_temp,
        scaled_avg_cell_temp,
        scaled_min_board_temp,
        scaled_max_board_temp,
        scaled_avg_board_temp
    );

    bool isospi_break_detected = ADBMS_is_break_detected(&g_bms);
    uint8_t isospi_break_index = ADBMS_get_break_index(&g_bms);
    adbms_state_t adbms_state  = ADBMS_get_state(&g_bms);

    CAN_SEND_bms_status(
        adbms_state,
        isospi_break_detected,
        isospi_break_index,
        ADBMS_get_cell_voltage_pec_err(&g_bms, 0U),
        ADBMS_get_cell_voltage_pec_err(&g_bms, 1U),
        ADBMS_get_cell_voltage_pec_err(&g_bms, 2U),
        ADBMS_get_cell_voltage_pec_err(&g_bms, 3U),
        ADBMS_get_cell_voltage_pec_err(&g_bms, 4U),
        ADBMS_get_cell_voltage_pec_err(&g_bms, 5U),
        ADBMS_get_gpio_voltage_pec_err(&g_bms, 0U),
        ADBMS_get_gpio_voltage_pec_err(&g_bms, 1U),
        ADBMS_get_gpio_voltage_pec_err(&g_bms, 2U),
        ADBMS_get_gpio_voltage_pec_err(&g_bms, 3U)
    );

    bool bms_in_fatal = adbms_state == ADBMS_STATE_FATAL;
    update_fault(FAULT_ID_BMS_DISCONNECTED, bms_in_fatal);

    // Only update after a completed + validated READ_LOOP cycle
    bool has_valid_reading = (prev_adbms_state == ADBMS_STATE_READ_LOOP) && (adbms_state == ADBMS_STATE_READ_LOOP);
    if (has_valid_reading) {
        update_fault(FAULT_ID_PACK_FULL, sum_voltage);
        update_fault(FAULT_ID_PACK_EMPTY, sum_voltage);
        update_fault(FAULT_ID_CELL_UNDERVOLTAGE, min_voltage);
        update_fault(FAULT_ID_CELL_OVERVOLTAGE, max_voltage);
        update_fault(FAULT_ID_PACK_OVERTEMP, max_cell_temp);
        update_fault(FAULT_ID_PACK_WARM, max_cell_temp);
        update_fault(FAULT_ID_PACK_COLD, min_cell_temp);
    }

    // Output high for fault (EV.7.3.4)
    // Hold low during SDC preset
    bool bms_fault = is_latched(FAULT_ID_BMS_DISCONNECTED)
                  || is_latched(FAULT_ID_CELL_OVERVOLTAGE)
                  || is_latched(FAULT_ID_CELL_UNDERVOLTAGE)
                  || is_latched(FAULT_ID_PACK_OVERTEMP);
    bool sdc_fault_out = (xTaskGetTickCount() >= BMS_SDC_PRE_BLANKING_MS) && bms_fault;
    PHAL_GPIO_write(BMS_SDC_CTRL_PORT, BMS_SDC_CTRL_PIN, sdc_fault_out);
}

void HardFault_Handler() {
    __disable_irq();
    SysTick->CTRL = 0;
    ERROR_LED_PORT->BSRR = (1U << ERROR_LED_PIN);
    while (1) {
        __asm__("NOP"); // spin
    }
}
