/**
 * @file tim_priv.c
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief Register-level helpers for the G4 timer driver
 */

#include <stddef.h>

#include "phal_G4/tim/tim_priv.h"
#include "phal_G4/rcc/rcc.h"

bool PHAL_TIM_priv_enableClock(TIM_TypeDef *tim) {
    if (tim == TIM1) {
        RCC->APB2ENR |= RCC_APB2ENR_TIM1EN;
        (void)RCC->APB2ENR; // wait until the clock is actually on
        return true;
    }
    if (tim == TIM8) {
        RCC->APB2ENR |= RCC_APB2ENR_TIM8EN;
        (void)RCC->APB2ENR;
        return true;
    }
    if (tim == TIM15) {
        RCC->APB2ENR |= RCC_APB2ENR_TIM15EN;
        (void)RCC->APB2ENR;
        return true;
    }
    if (tim == TIM16) {
        RCC->APB2ENR |= RCC_APB2ENR_TIM16EN;
        (void)RCC->APB2ENR;
        return true;
    }
    if (tim == TIM17) {
        RCC->APB2ENR |= RCC_APB2ENR_TIM17EN;
        (void)RCC->APB2ENR;
        return true;
    }
    if (tim == TIM20) {
        RCC->APB2ENR |= RCC_APB2ENR_TIM20EN;
        (void)RCC->APB2ENR;
        return true;
    }
    if (tim == TIM2) {
        RCC->APB1ENR1 |= RCC_APB1ENR1_TIM2EN;
        (void)RCC->APB1ENR1;
        return true;
    }
    if (tim == TIM3) {
        RCC->APB1ENR1 |= RCC_APB1ENR1_TIM3EN;
        (void)RCC->APB1ENR1;
        return true;
    }
    if (tim == TIM4) {
        RCC->APB1ENR1 |= RCC_APB1ENR1_TIM4EN;
        (void)RCC->APB1ENR1;
        return true;
    }
    if (tim == TIM5) {
        RCC->APB1ENR1 |= RCC_APB1ENR1_TIM5EN;
        (void)RCC->APB1ENR1;
        return true;
    }
    if (tim == TIM6) {
        RCC->APB1ENR1 |= RCC_APB1ENR1_TIM6EN;
        (void)RCC->APB1ENR1;
        return true;
    }
    if (tim == TIM7) {
        RCC->APB1ENR1 |= RCC_APB1ENR1_TIM7EN;
        (void)RCC->APB1ENR1;
        return true;
    }

    return false;
}

uint32_t PHAL_TIM_priv_getClockHz(TIM_TypeDef *tim) {
    // These timers live on APB2.
    if (tim == TIM1 || tim == TIM8 || tim == TIM15 || tim == TIM16 || tim == TIM17 || tim == TIM20) {
        return PHAL_RCC_getAPB2ClockHz();
    }

    // These timers live on APB1.
    if (tim == TIM2 || tim == TIM3 || tim == TIM4 || tim == TIM5 || tim == TIM6 || tim == TIM7) {
        return PHAL_RCC_getAPB1ClockHz();
    }

    return 0;
}

bool PHAL_TIM_priv_is32Bit(TIM_TypeDef *tim) {
    return tim == TIM2 || tim == TIM5;
}

bool PHAL_TIM_priv_initTimer(TIM_TypeDef *tim, uint16_t prescaler, uint32_t auto_reload) {
    if (!PHAL_TIM_priv_enableClock(tim)) {
        return false;
    }

    tim->CR1 = 0;
    tim->DIER = 0;

    tim->PSC = prescaler;
    tim->ARR = auto_reload;
    tim->CNT = 0;

    // PSC only updates on an update event, so force one now.
    tim->EGR = TIM_EGR_UG;
    tim->SR = 0;

    return true;
}

void PHAL_TIM_priv_start(TIM_TypeDef *tim) {
    tim->CR1 |= TIM_CR1_CEN;
}

void PHAL_TIM_priv_stop(TIM_TypeDef *tim) {
    tim->CR1 &= ~TIM_CR1_CEN;
}

uint32_t PHAL_TIM_priv_getCount(TIM_TypeDef *tim) {
    return tim->CNT;
}

uint32_t PHAL_TIM_priv_getPrescaler(TIM_TypeDef *tim) {
    return tim->PSC;
}

// Which NVIC line carries this timer's update interrupt.
static bool tim_get_irq(TIM_TypeDef *tim, IRQn_Type *irq) {
    if (tim == TIM1 || tim == TIM16) {
        *irq = TIM1_UP_TIM16_IRQn;
        return true;
    }
    if (tim == TIM8) {
        *irq = TIM8_UP_IRQn;
        return true;
    }
    if (tim == TIM15) {
        *irq = TIM1_BRK_TIM15_IRQn;
        return true;
    }
    if (tim == TIM17) {
        *irq = TIM1_TRG_COM_TIM17_IRQn;
        return true;
    }
    if (tim == TIM20) {
        *irq = TIM20_UP_IRQn;
        return true;
    }
    if (tim == TIM2) {
        *irq = TIM2_IRQn;
        return true;
    }
    if (tim == TIM3) {
        *irq = TIM3_IRQn;
        return true;
    }
    if (tim == TIM4) {
        *irq = TIM4_IRQn;
        return true;
    }
    if (tim == TIM5) {
        *irq = TIM5_IRQn;
        return true;
    }
    if (tim == TIM6) {
        *irq = TIM6_DAC_IRQn;
        return true;
    }
    if (tim == TIM7) {
        *irq = TIM7_DAC_IRQn;
        return true;
    }

    return false;
}

bool PHAL_TIM_priv_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority) {
    IRQn_Type irq;

    if (!tim_get_irq(tim, &irq)) {
        return false;
    }

    // Clear a leftover update flag so we don't jump into the handler immediately.
    tim->SR &= ~TIM_SR_UIF;
    tim->DIER |= TIM_DIER_UIE;

    NVIC_SetPriority(irq, priority);
    NVIC_EnableIRQ(irq);
    return true;
}

void PHAL_TIM_priv_disableUpdateIrq(TIM_TypeDef *tim) {
    tim->DIER &= ~TIM_DIER_UIE;
}

bool PHAL_TIM_priv_takeUpdate(TIM_TypeDef *tim) {
    // Interrupt not turned on, or the flag isn't set.
    if ((tim->DIER & TIM_DIER_UIE) == 0 || (tim->SR & TIM_SR_UIF) == 0) {
        return false;
    }

    tim->SR &= ~TIM_SR_UIF;
    return true;
}
