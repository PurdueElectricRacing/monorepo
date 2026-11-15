/**
 * @file main.c
 * @brief "PDU" node source code
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "main.h"

/* System Includes */
#include "fault_library/faults_common.h"
#include "can_library/generated/PDU.h"
#include "rtos/rtos.h"
#include "phal_G4/gpio/gpio.h"
#include "phal_G4/pin_defs/g474ret6.h"
#include "phal_G4/rcc/rcc.h"
#include "phal_G4/adc/adc.h"
#include "utils/countof.h"
#include "watchdog/watchdog.h"
#include "heartbeat/heartbeat.h"
#include "diagnostics/diagnostics.h"

/* Module Includes */
#include "cooling_fsm.h"
#include "current_sense.h"
#include "lv_batt.h"
#include "telemetry.h"

PHAL_GPIO_InitConfig_t gpio_config[] = {
    // Status indicators
    PHAL_GPIO_INIT_OUTPUT(HEARTBEAT_LED_PORT, HEARTBEAT_LED_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(ERROR_LED_PORT, ERROR_LED_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CONNECTION_LED_PORT, CONNECTION_LED_PIN, GPIO_OUTPUT_LOW_SPEED),

    // Switch control lines
    PHAL_GPIO_INIT_OUTPUT(CTRL1_PORT, CTRL1_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL3_PORT, CTRL3_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL4_PORT, CTRL4_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL5_PORT, CTRL5_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL6_PORT, CTRL6_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL7_PORT, CTRL7_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL8_PORT, CTRL8_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL9_PORT, CTRL9_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL10_PORT, CTRL10_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL11_PORT, CTRL11_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL12_PORT, CTRL12_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL13_PORT, CTRL13_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL14_PORT, CTRL14_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL15_PORT, CTRL15_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL16_PORT, CTRL16_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL17_PORT, CTRL17_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL18_PORT, CTRL18_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL19_PORT, CTRL19_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL20_PORT, CTRL20_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(CTRL21_PORT, CTRL21_PIN, GPIO_OUTPUT_LOW_SPEED),

    // Analog multiplexer controls
    PHAL_GPIO_INIT_OUTPUT(MUX1_CTRL_A_PORT, MUX1_CTRL_A_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(MUX1_CTRL_B_PORT, MUX1_CTRL_B_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(MUX1_CTRL_C_PORT, MUX1_CTRL_C_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(MUX2_CTRL_A_PORT, MUX2_CTRL_A_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(MUX2_CTRL_B_PORT, MUX2_CTRL_B_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(MUX2_CTRL_C_PORT, MUX2_CTRL_C_PIN, GPIO_OUTPUT_LOW_SPEED),
    PHAL_GPIO_INIT_OUTPUT(MUX2_CTRL_D_PORT, MUX2_CTRL_D_PIN, GPIO_OUTPUT_LOW_SPEED),

    // VCAN
    PHAL_PIN_DEFS_FDCAN1_TX_PA12,
    PHAL_PIN_DEFS_FDCAN1_RX_PA11,

    // SCAN
    PHAL_PIN_DEFS_FDCAN2_TX_PB13,
    PHAL_PIN_DEFS_FDCAN2_RX_PB12
};

static const PHAL_ADC_InitConfig_t adc_config[] = {
    PHAL_ADC_INIT(LVBATT_VS_PORT, LVBATT_VS_PIN),
    PHAL_ADC_INIT(LVBATT_CS_PORT, LVBATT_CS_PIN),
    PHAL_ADC_INIT(MUX1_OUT_PORT, MUX1_OUT_PIN),
    PHAL_ADC_INIT(MUX2_OUT_PORT, MUX2_OUT_PIN),
};

void HardFault_Handler();

// Thread Defines
DEFINE_CAN_TASKS();
RTOS_DEFINE_TASK(fault_library_periodic, PDU_FAULT_SYNC_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_1024);
RTOS_DEFINE_TASK(cooling_fsm_periodic, COOLING_FSM_PERIOD_MS, TASK_PRIORITY_LOW, STACK_1024);
RTOS_DEFINE_TASK(current_sense_periodic, CURRENT_SENSE_TASK_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
RTOS_DEFINE_TASK(lv_batt_periodic, LV_BATT_TASK_PERIOD_MS, TASK_PRIORITY_NORMAL, STACK_2048);
RTOS_DEFINE_TASK(SWITCH_enable_all, 0, TASK_PRIORITY_LOW, STACK_512);
RTOS_DEFINE_TASK(report_telemetry_02hz, TELEMETRY_02HZ_PERIOD_MS, TASK_PRIORITY_LOW, STACK_512);
DEFINE_WATCHDOG_TASK();
DEFINE_HEARTBEAT_TASK(nullptr);
DEFINE_DIAGNOSTICS_TASK(CAN_SEND_pdu_diag_task, CAN_SEND_pdu_diag_summary, CAN_SEND_pdu_diag_name);

int main() {
    // Hardware Initialization
    PHAL_RCC_init(PHAL_RCC_HSE_16MHZ);
    WDG_init();
    if (!PHAL_GPIO_init(gpio_config, countof(gpio_config))) {
        HardFault_Handler();
    }
    if (!PHAL_ADC_init(adc_config, countof(adc_config))) {
        HardFault_Handler();
    }

    CAN_init();

    lv_batt_init();

    // Disable all switches immediately on startup
    // SWITCH_enable_all will do the proper enabling of switches in a safe order
    for (switch_id_t id = 0; id < NUM_SWITCHES; id++) {
        SWITCH_disable(id);
    }

    START_CAN_TASKS();
    CAN_SEND_pdu_init(WDG_get_CSR());
    RTOS_START_TASK(fault_library_periodic);
    RTOS_START_TASK(current_sense_periodic);
    RTOS_START_TASK(lv_batt_periodic);
    RTOS_START_TASK(cooling_fsm_periodic);
    RTOS_START_TASK(SWITCH_enable_all);
    RTOS_START_TASK(report_telemetry_02hz);
    START_WATCHDOG_TASK();
    START_HEARTBEAT_TASK();
    START_DIAGNOSTICS_TASK();

    vTaskStartScheduler();

    return 0;
}

void HardFault_Handler() {
    __disable_irq();
    SysTick->CTRL = 0;
    ERROR_LED_PORT->BSRR = (1U << ERROR_LED_PIN);
    while (1) {
        __asm__("NOP"); // spin
    }
}
