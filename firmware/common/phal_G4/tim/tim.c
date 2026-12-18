/**
 * @file tim.c
 * @brief Basic timer driver for the STM32G4
 * @author Aditya Saini (saini91@purdue.edu)
 * @author Amruth Nadimpally
 */
#include "phal_G4/tim/tim.h"

#include "phal_G4/tim/tim_priv.h"

bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz) {
    if (tim == nullptr || frequency_hz == 0U) {
        return false;
    }

    uint32_t clock_hz = PHAL_TIM_priv_getClockHz(tim);
    if (clock_hz == 0U) {
        return false;
    }

    // How many timer-clock ticks fit in one period.
    // frequency = clock / ((prescaler + 1) * (auto_reload + 1))
    // ARR = 0 blocks the counter on STM32G4, so at least 2 ticks are required.
    uint32_t ticks = clock_hz / frequency_hz;
    if (ticks < 2U) {
        return false;
    }

    uint32_t prescaler = 0U;

    // 16-bit timers can only count to 65535, so slow the clock down first.
    if (!PHAL_TIM_priv_is32Bit(tim) && ticks > PHAL_TIM_PRIV_16BIT_COUNTS) {
        prescaler = ticks / PHAL_TIM_PRIV_16BIT_COUNTS;
        if (prescaler >= PHAL_TIM_PRIV_16BIT_COUNTS) {
            return false;
        }

        ticks = ticks / (prescaler + 1U);
        if (ticks < 2U) {
            return false;
        }
    }

    uint32_t auto_reload = ticks - 1U;

    return PHAL_TIM_priv_initTimer(tim, (uint16_t)prescaler, auto_reload);
}

bool PHAL_TIM_start(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0U) {
        return false;
    }

    PHAL_TIM_priv_start(tim);
    return true;
}

bool PHAL_TIM_stop(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0U) {
        return false;
    }

    PHAL_TIM_priv_stop(tim);
    return true;
}

uint32_t PHAL_TIM_getCount(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0U) {
        return 0U;
    }

    return PHAL_TIM_priv_getCount(tim);
}

uint32_t PHAL_TIM_getTickHz(TIM_TypeDef *tim) {
    uint32_t clock_hz = PHAL_TIM_priv_getClockHz(tim);
    if (clock_hz == 0U) {
        return 0U;
    }

    return clock_hz / (PHAL_TIM_priv_getPrescaler(tim) + 1U);
}

bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0U || priority >= (1U << __NVIC_PRIO_BITS)) {
        return false;
    }

    return PHAL_TIM_priv_enableUpdateIrq(tim, priority);
}

bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0U) {
        return false;
    }

    PHAL_TIM_priv_disableUpdateIrq(tim);
    return true;
}

bool PHAL_TIM_initPwmInput(TIM_TypeDef *tim, const PHAL_TIM_PwmInputConfig_t *config) {
    if (config == nullptr || config->tick_hz == 0U) {
        return false;
    }
    if (config->channel != 1U && config->channel != 2U) {
        return false;
    }
    if (config->filter > PHAL_TIM_PRIV_MAX_INPUT_FILTER || config->irq_priority >= (1U << __NVIC_PRIO_BITS)) {
        return false;
    }

    uint32_t clock_hz = PHAL_TIM_priv_getClockHz(tim);
    if (clock_hz == 0U || config->tick_hz > clock_hz) {
        return false;
    }

    // Round to the nearest divider so the tick rate is as close as we can get.
    uint32_t divider = (clock_hz + (config->tick_hz / 2U)) / config->tick_hz;
    if (divider > PHAL_TIM_PRIV_16BIT_COUNTS) {
        return false;
    }

    return PHAL_TIM_priv_initPwmInput(tim, (uint16_t)(divider - 1U), config->channel, config->filter, config->irq_priority);
}

[[gnu::weak]]
void PHAL_TIM_updateCallback(TIM_TypeDef *tim) {
    (void)tim;
}

[[gnu::weak]]
void PHAL_TIM_pwmInputCallback(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t capture) {
    (void)tim;
    (void)capture;
}

[[gnu::always_inline]]
static inline void tim_on_update(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_takeUpdate(tim)) {
        PHAL_TIM_updateCallback(tim);
    }
}

[[gnu::always_inline]]
static inline void tim_on_capture(TIM_TypeDef *tim) {
    PHAL_TIM_PwmInput_t capture = {0};
    if (PHAL_TIM_priv_takePwmInput(tim, &capture)) {
        PHAL_TIM_pwmInputCallback(tim, capture);
    }
}

// Each handler dispatches only the events routed to its NVIC vector.
void TIM1_UP_TIM16_IRQHandler(void) {
    tim_on_update(TIM1);
    tim_on_update(TIM16);
}

void TIM1_BRK_TIM15_IRQHandler(void) {
    tim_on_capture(TIM15);
    tim_on_update(TIM15);
}

void TIM1_TRG_COM_TIM17_IRQHandler(void) {
    tim_on_update(TIM17);
}

void TIM1_CC_IRQHandler(void) {
    tim_on_capture(TIM1);
}

void TIM2_IRQHandler(void) {
    tim_on_capture(TIM2);
    tim_on_update(TIM2);
}

void TIM3_IRQHandler(void) {
    tim_on_capture(TIM3);
    tim_on_update(TIM3);
}

void TIM4_IRQHandler(void) {
    tim_on_capture(TIM4);
    tim_on_update(TIM4);
}

void TIM5_IRQHandler(void) {
    tim_on_capture(TIM5);
    tim_on_update(TIM5);
}

void TIM6_DAC_IRQHandler(void) {
    tim_on_update(TIM6);
}

void TIM7_DAC_IRQHandler(void) {
    tim_on_update(TIM7);
}

void TIM8_UP_IRQHandler(void) {
    tim_on_update(TIM8);
}

void TIM8_CC_IRQHandler(void) {
    tim_on_capture(TIM8);
}

void TIM20_UP_IRQHandler(void) {
    tim_on_update(TIM20);
}

void TIM20_CC_IRQHandler(void) {
    tim_on_capture(TIM20);
}
