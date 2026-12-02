/**
 * @file tim.c
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief G4 TIM PHAL
 * @version 0.1
 */

#include <stddef.h>

#include "common/phal_G4/tim/tim.h"
#include "common/phal_G4/tim/tim_priv.h"

/// ARR = 0 holds the counter at zero, so a period needs at least two ticks.
static constexpr uint64_t TIM_MIN_PERIOD_TICKS = 2U;

bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz) {
    const PHAL_TIM_HwMap_t *map = PHAL_TIM_priv_getHwMap(tim);
    if (map == nullptr || frequency_hz == 0U) {
        return false;
    }

    /*
     * update frequency = timer_clock / ((PSC + 1) * (ARR + 1))
     *
     * Work in 64 bits: ARR + 1 reaches 2^32 on the 32-bit timers.
     */
    /// Timer input clock in Hz.
    const uint64_t clock_hz = PHAL_TIM_priv_getClockHz(map);
    /// Timer clock ticks in one update period, before any prescaling.
    const uint64_t period_ticks = clock_hz / frequency_hz;

    if (period_ticks < TIM_MIN_PERIOD_TICKS) {
        return false;
    }

    /// Longest period the counter can hold, in counter ticks (ARR + 1).
    const uint64_t max_period = (uint64_t)map->counter_max + 1U;

    /// Smallest clock divider (PSC + 1) that fits the period in the counter.
    const uint64_t divider = (period_ticks + max_period - 1U) / max_period;

    if (divider > TIM_PRIV_MAX_DIVIDER) {
        return false;
    }

    /// Counter ticks per period (ARR + 1), rounded to the nearest tick.
    const uint64_t ticks_per_divided_period = (uint64_t)frequency_hz * divider;
    const uint64_t reload_ticks = (clock_hz + (ticks_per_divided_period / 2U)) / ticks_per_divided_period;

    if (reload_ticks < TIM_MIN_PERIOD_TICKS || reload_ticks > max_period) {
        return false;
    }

    PHAL_TIM_priv_configure(map, (uint16_t)(divider - 1U), (uint32_t)(reload_ticks - 1U));
    return true;
}

bool PHAL_TIM_start(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getHwMap(tim) == nullptr) {
        return false;
    }

    PHAL_TIM_priv_start(tim);
    return true;
}

bool PHAL_TIM_stop(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getHwMap(tim) == nullptr) {
        return false;
    }

    PHAL_TIM_priv_stop(tim);
    return true;
}

uint32_t PHAL_TIM_getCount(const TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getHwMap(tim) == nullptr) {
        return 0U;
    }

    return PHAL_TIM_priv_getCount(tim);
}

uint32_t PHAL_TIM_getTickHz(const TIM_TypeDef *tim) {
    const PHAL_TIM_HwMap_t *map = PHAL_TIM_priv_getHwMap(tim);
    if (map == nullptr) {
        return 0U;
    }

    return PHAL_TIM_priv_getClockHz(map) / (PHAL_TIM_priv_getPrescaler(tim) + 1U);
}

bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t irq_priority) {
    const PHAL_TIM_HwMap_t *map = PHAL_TIM_priv_getHwMap(tim);
    if (map == nullptr || irq_priority >= (1U << __NVIC_PRIO_BITS)) {
        return false;
    }

    PHAL_TIM_priv_enableUpdateIrq(map, irq_priority);
    return true;
}

bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getHwMap(tim) == nullptr) {
        return false;
    }

    PHAL_TIM_priv_disableUpdateIrq(tim);
    return true;
}

[[gnu::weak]]
void PHAL_TIM_updateCallback(TIM_TypeDef *tim) {
    (void)tim;
}

/// Run the callback if tim raised the update interrupt that entered this vector.
static void tim_dispatchUpdate(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_takeUpdate(tim)) {
        PHAL_TIM_updateCallback(tim);
    }
}

/*
 * Several vectors are shared, so each handler checks every timer routed to it.
 * Reading the registers of a timer whose clock is off returns 0, so an unused
 * sibling never looks pending.
 */
void TIM1_UP_TIM16_IRQHandler(void) {
    tim_dispatchUpdate(TIM1);
    tim_dispatchUpdate(TIM16);
}

void TIM1_BRK_TIM15_IRQHandler(void) {
    tim_dispatchUpdate(TIM15);
}

void TIM1_TRG_COM_TIM17_IRQHandler(void) {
    tim_dispatchUpdate(TIM17);
}

void TIM2_IRQHandler(void) {
    tim_dispatchUpdate(TIM2);
}

void TIM3_IRQHandler(void) {
    tim_dispatchUpdate(TIM3);
}

void TIM4_IRQHandler(void) {
    tim_dispatchUpdate(TIM4);
}

void TIM5_IRQHandler(void) {
    tim_dispatchUpdate(TIM5);
}

void TIM6_DAC_IRQHandler(void) {
    tim_dispatchUpdate(TIM6);
}

void TIM7_DAC_IRQHandler(void) {
    tim_dispatchUpdate(TIM7);
}

void TIM8_UP_IRQHandler(void) {
    tim_dispatchUpdate(TIM8);
}

void TIM20_UP_IRQHandler(void) {
    tim_dispatchUpdate(TIM20);
}
