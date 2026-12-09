/**
 * @file imd.c
 * @brief ABOX IMD PWM capture and CAN reporting
 *
 * @author Aditya Saini (saini19@purdue.edu)
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#include "imd.h"
#include "imd_decode.h"

#include "can_library/generated/A_BOX.h"
#include "phal_G4/gpio/gpio.h"
#include "phal_G4/tim/tim.h"
#include "rtos/rtos.h"
#include "main.h"


static volatile imd_capture_tracker_t g_capture = {0};


bool imd_init(void) {
    // PC12 AF1 routes IMD LS to TIM5_CH2.
    const PHAL_TIM_PwmInputConfig_t config = {
        .tick_hz      = IMD_TIMER_TICK_HZ,
        .channel      = 2,
        .filter       = 3, // 8 samples at the timer clock
        .irq_priority = IMD_CAPTURE_IRQ_PRIORITY,
    };

    g_capture = (imd_capture_tracker_t){0};

    if (!PHAL_TIM_initPwmInput(IMD_PWM_LS_TIM, &config)) {
        return false;
    }

    return PHAL_TIM_start(IMD_PWM_LS_TIM);
}

void TIM5_IRQHandler(void) {
    PHAL_TIM_irqHandler(IMD_PWM_LS_TIM);
}

void PHAL_TIM_pwmInputCallback(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t capture) {
    if (tim != IMD_PWM_LS_TIM) {
        return;
    }

    uint32_t now_ms = xTaskGetTickCountFromISR();
    imd_capture_update(&g_capture, capture.period_ticks, capture.high_ticks, now_ms, capture.valid);
}


void imd_periodic(void) {
    taskENTER_CRITICAL();
    imd_capture_t capture = g_capture.latest;
    uint32_t now_ms = xTaskGetTickCount();
    taskEXIT_CRITICAL();

    imd_measurement_t measurement = imd_decode(&capture, now_ms);
    bool imd_status = PHAL_GPIO_read(IMD_STATUS_PORT, IMD_STATUS_PIN);
    CAN_SEND_imd_state(
        measurement.state,
        imd_status,
        measurement.quality,
        measurement.r_iso_kohm
    );
}

static_assert(IMD_STATE_PERIOD_MS == IMD_PERIOD_MS);
