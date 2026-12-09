#ifndef PHAL_TIM_H
#define PHAL_TIM_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

typedef struct {
    uint32_t tick_hz;
    uint8_t channel;
    uint8_t filter;
    uint32_t irq_priority;
} PHAL_TIM_PwmInputConfig_t;

typedef struct {
    uint32_t period_ticks;
    uint32_t high_ticks;
    bool valid;
} PHAL_TIM_PwmInput_t;

bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz);

bool PHAL_TIM_start(TIM_TypeDef *tim);

bool PHAL_TIM_stop(TIM_TypeDef *tim);

uint32_t PHAL_TIM_getCount(TIM_TypeDef *tim);

uint32_t PHAL_TIM_getTickHz(TIM_TypeDef *tim);

bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority);

bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim);

bool PHAL_TIM_initPwmInput(TIM_TypeDef *tim, const PHAL_TIM_PwmInputConfig_t *config);

void PHAL_TIM_irqHandler(TIM_TypeDef *tim);

extern void PHAL_TIM_updateCallback(TIM_TypeDef *tim);

extern void PHAL_TIM_pwmInputCallback(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t capture);

#endif // PHAL_TIM_H
