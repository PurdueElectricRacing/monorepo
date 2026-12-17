/**
 * @file tim_priv.c
 * @brief Register-level helpers for the G4 timer driver
 * @author Aditya Saini (saini91@purdue.edu)
 * @author Amruth Nadimpally
 */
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

    tim->CR1 = 0U;
    tim->DIER = 0U;

    tim->PSC = prescaler;
    tim->ARR = auto_reload;
    tim->CNT = 0U;

    // PSC only updates on an update event, so force one now.
    tim->EGR = TIM_EGR_UG;
    tim->SR = 0U;

    return true;
}

void PHAL_TIM_priv_start(TIM_TypeDef *tim) {
    if ((tim->DIER & (TIM_DIER_CC1IE | TIM_DIER_CC2IE)) != 0U) {
        tim->SR = (uint32_t)~(TIM_SR_UIF | TIM_SR_CC1IF | TIM_SR_CC2IF | TIM_SR_CC1OF | TIM_SR_CC2OF);
        tim->CR1 |= TIM_CR1_CEN;
        tim->CCER |= TIM_CCER_CC1E | TIM_CCER_CC2E;
        return;
    }

    tim->CR1 |= TIM_CR1_CEN;
}

void PHAL_TIM_priv_stop(TIM_TypeDef *tim) {
    if ((tim->DIER & (TIM_DIER_CC1IE | TIM_DIER_CC2IE)) != 0U) {
        tim->CCER &= ~(TIM_CCER_CC1E | TIM_CCER_CC2E);
        tim->SR = (uint32_t)~(TIM_SR_CC1IF | TIM_SR_CC2IF | TIM_SR_CC1OF | TIM_SR_CC2OF);
    }

    tim->CR1 &= ~TIM_CR1_CEN;
}

uint32_t PHAL_TIM_priv_getCount(TIM_TypeDef *tim) {
    return tim->CNT;
}

uint32_t PHAL_TIM_priv_getPrescaler(TIM_TypeDef *tim) {
    return tim->PSC;
}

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
    IRQn_Type irq = (IRQn_Type)0;
    if (!tim_get_irq(tim, &irq)) {
        return false;
    }

    // Clear a leftover update flag so we don't jump into the handler immediately.
    // SR bits clear when written with 0 and ignore 1, so don't read-modify-write
    // or we could wipe a flag that sets in between.
    tim->SR = (uint32_t)~TIM_SR_UIF;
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
    if ((tim->DIER & TIM_DIER_UIE) == 0U || (tim->SR & TIM_SR_UIF) == 0U) {
        return false;
    }

    tim->SR = (uint32_t)~TIM_SR_UIF;
    return true;
}

// Which NVIC line carries this timer's capture interrupts. Only timers that
// have channels 1 and 2 plus the slave-mode controller can do PWM input.
static bool tim_get_capture_irq(TIM_TypeDef *tim, IRQn_Type *irq) {
    if (tim == TIM1) {
        *irq = TIM1_CC_IRQn;
        return true;
    }
    if (tim == TIM8) {
        *irq = TIM8_CC_IRQn;
        return true;
    }
    if (tim == TIM20) {
        *irq = TIM20_CC_IRQn;
        return true;
    }
    if (tim == TIM15) {
        *irq = TIM1_BRK_TIM15_IRQn;
        return true;
    }
    if (tim == TIM2 || tim == TIM3 || tim == TIM4 || tim == TIM5) {
        return tim_get_irq(tim, irq);
    }

    return false;
}

bool PHAL_TIM_priv_initPwmInput(TIM_TypeDef *tim, uint16_t prescaler, uint8_t channel, uint8_t filter, uint32_t priority) {
    IRQn_Type irq = (IRQn_Type)0;
    if (!tim_get_capture_irq(tim, &irq)) {
        return false;
    }

    // 16-bit wrap on every timer, so a cycle longer than 65536 ticks sets UIF
    // and gets reported as not valid.
    if (!PHAL_TIM_priv_initTimer(tim, prescaler, PHAL_TIM_PRIV_16BIT_COUNTS - 1U)) {
        return false;
    }

    // CC1S/CC2S are writable only while the channels are disabled (CC1E = CC2E = 0).
    tim->CCER = 0U;
    tim->SMCR = 0U;

    // Same filter on both channels since they watch the same pin.
    uint32_t filter_bits = ((uint32_t)filter << TIM_CCMR1_IC1F_Pos) | ((uint32_t)filter << TIM_CCMR1_IC2F_Pos);

    if (channel == 1U) {
        // CH1 captures TI1 rising edges (period), CH2 captures TI1 falling edges (high time).
        // Captures stay disabled (CC1E = CC2E = 0) until PHAL_TIM_priv_start().
        tim->CCMR1 = TIM_CCMR1_CC1S_0 | TIM_CCMR1_CC2S_1 | filter_bits;
        tim->CCER = TIM_CCER_CC2P;

        // TS = 00101 (TI1FP1), SMS = 0100 (reset): each rising edge restarts the count.
        tim->SMCR = TIM_SMCR_TS_2 | TIM_SMCR_TS_0 | TIM_SMCR_SMS_2;
        tim->DIER = TIM_DIER_CC1IE;
    } else {
        // CH2 captures TI2 rising edges (period), CH1 captures TI2 falling edges (high time).
        // Captures stay disabled (CC1E = CC2E = 0) until PHAL_TIM_priv_start().
        tim->CCMR1 = TIM_CCMR1_CC2S_0 | TIM_CCMR1_CC1S_1 | filter_bits;
        tim->CCER = TIM_CCER_CC1P;

        // TS = 00110 (TI2FP2), SMS = 0100 (reset): each rising edge restarts the count.
        tim->SMCR = TIM_SMCR_TS_2 | TIM_SMCR_TS_1 | TIM_SMCR_SMS_2;
        tim->DIER = TIM_DIER_CC2IE;
    }

    tim->SR = 0U;

    // URS: the reset on each rising edge must not set UIF. Only a real
    // overflow should, since that's how a too-long cycle gets flagged.
    tim->CR1 = TIM_CR1_URS;

    NVIC_ClearPendingIRQ(irq);
    NVIC_SetPriority(irq, priority);
    NVIC_EnableIRQ(irq);
    return true;
}

bool PHAL_TIM_priv_takePwmInput(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t *capture) {
    uint32_t period_flag = 0U;
    uint32_t high_flag = 0U;

    // The capture interrupt we turned on tells us which channel has the period.
    if ((tim->DIER & TIM_DIER_CC2IE) != 0U) {
        period_flag = TIM_SR_CC2IF;
        high_flag = TIM_SR_CC1IF;
    } else if ((tim->DIER & TIM_DIER_CC1IE) != 0U) {
        period_flag = TIM_SR_CC1IF;
        high_flag = TIM_SR_CC2IF;
    } else {
        return false;
    }

    uint32_t before = tim->SR;
    if ((before & period_flag) == 0U) {
        return false;
    }

    // Reading a CCR clears its CCxIF.
    if (period_flag == TIM_SR_CC2IF) {
        capture->period_ticks = tim->CCR2;
        capture->high_ticks = tim->CCR1;
    } else {
        capture->period_ticks = tim->CCR1;
        capture->high_ticks = tim->CCR2;
    }

    // Check again for edges or errors that showed up while we were reading.
    uint32_t after = tim->SR;
    uint32_t errors = TIM_SR_UIF | TIM_SR_CC1OF | TIM_SR_CC2OF;

    // Need a falling edge since the last rising edge, no overflow or missed
    // captures, and no new edge during the reads.
    capture->valid = (before & high_flag) != 0U &&
        ((before | after) & errors) == 0U &&
        (after & (TIM_SR_CC1IF | TIM_SR_CC2IF)) == 0U;

    // Clear only the error flags we saw so a new capture flag isn't lost.
    tim->SR = ~((before | after) & errors);
    return true;
}
