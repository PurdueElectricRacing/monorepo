#include <stddef.h>

#include "phal_G4/tim/tim.h"
#include "phal_G4/tim/tim_priv.h"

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

bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0 || priority > 15U) {
        return false;
    }

    return PHAL_TIM_priv_enableUpdateIrq(tim, priority);
}

bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim) {
    if (PHAL_TIM_priv_getClockHz(tim) == 0) {
        return false;
    }

    PHAL_TIM_priv_disableUpdateIrq(tim);
    return true;
}

bool PHAL_TIM_initPwmInput(TIM_TypeDef *tim, const PHAL_TIM_PwmInputConfig_t *config) {
    uint32_t clock_hz;
    uint32_t divider;

    if (config == NULL || config->tick_hz == 0) {
        return false;
    }
    if (config->channel != 1 && config->channel != 2) {
        return false;
    }
    if (config->filter > 15U || config->irq_priority > 15U) {
        return false;
    }

    clock_hz = PHAL_TIM_priv_getClockHz(tim);
    if (clock_hz == 0) {
        return false;
    }

    // Round to the nearest divider so the tick rate is as close as we can get.
    divider = (clock_hz + (config->tick_hz / 2U)) / config->tick_hz;
    if (divider == 0) {
        divider = 1;
    }
    if (divider > 65536U) {
        return false;
    }

    return PHAL_TIM_priv_initPwmInput(tim, (uint16_t)(divider - 1U), config->channel, config->filter, config->irq_priority);
}

void PHAL_TIM_irqHandler(TIM_TypeDef *tim) {
    PHAL_TIM_PwmInput_t capture = {0};

    if (PHAL_TIM_priv_takePwmInput(tim, &capture)) {
        PHAL_TIM_pwmInputCallback(tim, capture);
    }

    if (PHAL_TIM_priv_takeUpdate(tim)) {
        PHAL_TIM_updateCallback(tim);
    }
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
