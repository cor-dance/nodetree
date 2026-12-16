// ESP32_GENERIC_C6 (4 MiB flash) with nodetree; see mpconfigboard.cmake.

#define MICROPY_HW_BOARD_NAME               "ESP32C6 module with nodetree"
#define MICROPY_HW_MCU_NAME                 "ESP32C6"

#define MICROPY_PY_MACHINE_I2S              (0)

// Enable UART REPL for modules that have an external USB-UART and don't use native USB.
#define MICROPY_HW_ENABLE_UART_REPL         (1)
