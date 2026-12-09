#ifndef PHAL_TIM_PRIV_H
#define PHAL_TIM_PRIV_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

#include "phal_G4/tim/tim.h"

bool PHAL_TIM_priv_enableClock(TIM_TypeDef *tim);

uint32_t PHAL_TIM_priv_getClockHz(TIM_TypeDef *tim);

bool PHAL_TIM_priv_is32Bit(TIM_TypeDef *tim);

bool PHAL_TIM_priv_initTimer(TIM_TypeDef *tim, uint16_t prescaler, uint32_t auto_reload);

void PHAL_TIM_priv_start(TIM_TypeDef *tim);
void PHAL_TIM_priv_stop(TIM_TypeDef *tim);

uint32_t PHAL_TIM_priv_getCount(TIM_TypeDef *tim);
uint32_t PHAL_TIM_priv_getPrescaler(TIM_TypeDef *tim);

bool PHAL_TIM_priv_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority);

void PHAL_TIM_priv_disableUpdateIrq(TIM_TypeDef *tim);

bool PHAL_TIM_priv_takeUpdate(TIM_TypeDef *tim);

bool PHAL_TIM_priv_initPwmInput(TIM_TypeDef *tim, uint16_t prescaler, uint8_t channel, uint8_t filter, uint32_t priority);

bool PHAL_TIM_priv_takePwmInput(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t *capture);

#endif // PHAL_TIM_PRIV_H
