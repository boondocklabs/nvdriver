/* Decode the colon-delimited ranges in the stock class headers for bindgen. */
#include "cla16f.h"
#include "clc46f.h"
#include "clc86f.h"

#define RANGE(name, field) name##_LO = (0 ? field), name##_HI = (1 ? field)
#define FIELD(chip, name, field) RANGE(chip##_##name, NV##chip##_##field)
#define FIELDS(chip)                            \
    FIELD(chip, GET, GP_ENTRY0_GET),            \
    FIELD(chip, ADDR_HIGH, GP_ENTRY1_GET_HI),   \
    FIELD(chip, LENGTH, GP_ENTRY1_LENGTH),      \
    FIELD(chip, SYNC, GP_ENTRY1_SYNC)

enum {
    FIELDS(A16F),
    FIELDS(C46F),
    FIELDS(C86F),
    FIELD(A16F, PRIV, GP_ENTRY1_PRIV),
    A16F_PRIV_KERNEL = NVA16F_GP_ENTRY1_PRIV_KERNEL,
};
