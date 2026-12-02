/**
 * @file tim.c
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief Basic timer driver for the STM32G4
 */

#include <stddef.h>

#include "phal_G4/tim/tim.h"
#include "phal_G4/tim/tim_priv.h"

// One callback for every timer. The handler passes which timer fired.
static void (*tim_callback)(TIM_TypeDef *tim) = NULL;

bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz) {
    uint32_t clock_hz;
    uint32_t ticks;
    uint32_t prescaler;
    uint32_t auto_reload;

    if (tim == NULL || frequency_hz == 0) {
        return false;
    }

    clock_hz = PHAL_TIM_priv_getClockHz(tim);
    if (clock_hz == 0) {
        return false;
    }

    // How many timer-clock ticks fit in one period.
    // frequency = clock / ((prescaler + 1) * (auto_reload + 1))
    ticks = clock_hz / frequency_hz;
    if (ticks < 2) {
        return false;
    }

    prescaler = 0;

    // 16-bit timers can only count to 65535, so slow the clock down first.
    // TIM2 and TIM5 are 32-bit and can hold the whole count.
    if (!PHAL_TIM_priv_is32Bit(tim) && ticks > 65536U) {
        prescaler = ticks / 65536U;
        if (prescaler > 65535U) {
            return false;
        }

        ticks = ticks / (prescaler + 1U);
        if (ticks < 2) {
            return false;
        }
    }

    auto_reload = ticks - 1U;

    return PHAL_TIM_priv_initTimer(tim, (uint16_t)prescaler, auto_reload);
}

bool PHAL_TIM_start(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0) {
        return false;
    }

    PHAL_TIM_priv_start(tim);
    return true;
}

bool PHAL_TIM_stop(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0) {
        return false;
    }

    PHAL_TIM_priv_stop(tim);
    return true;
}

uint32_t PHAL_TIM_getCount(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0) {
        return 0;
    }

    return PHAL_TIM_priv_getCount(tim);
}

uint32_t PHAL_TIM_getTickHz(TIM_TypeDef *tim) {
    uint32_t clock_hz;

    clock_hz = PHAL_TIM_priv_getClockHz(tim);
    if (clock_hz == 0) {
        return 0;
    }

    return clock_hz / (PHAL_TIM_priv_getPrescaler(tim) + 1U);
}

bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority, void (*callback)(TIM_TypeDef *which)) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0 || priority > 15U) {
        return false;
    }

    tim_callback = callback;
    return PHAL_TIM_priv_enableUpdateIrq(tim, priority);
}

bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0) {
        return false;
    }

    PHAL_TIM_priv_disableUpdateIrq(tim);
    return true;
}

// Called from the IRQ handlers below.
static void tim_on_update(TIM_TypeDef *tim) {
    if (!PHAL_TIM_priv_takeUpdate(tim)) {
        return;
    }

    if (tim_callback != NULL) {
        tim_callback(tim);
    }
}

// Some of these lines are shared by two timers, so check both.
void TIM1_UP_TIM16_IRQHandler(void) {
    tim_on_update(TIM1);
    tim_on_update(TIM16);
}

void TIM1_BRK_TIM15_IRQHandler(void) {
    tim_on_update(TIM15);
}

void TIM1_TRG_COM_TIM17_IRQHandler(void) {
    tim_on_update(TIM17);
}

void TIM2_IRQHandler(void) {
    tim_on_update(TIM2);
}

void TIM3_IRQHandler(void) {
    tim_on_update(TIM3);
}

void TIM4_IRQHandler(void) {
    tim_on_update(TIM4);
}

void TIM5_IRQHandler(void) {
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

void TIM20_UP_IRQHandler(void) {
    tim_on_update(TIM20);
}
