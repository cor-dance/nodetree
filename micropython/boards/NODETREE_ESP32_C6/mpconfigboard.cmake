# ESP32_GENERIC_C6 with a larger app partition for nodetree.
#
# MicroPython plus nodetree (with BLE) is about 2.0 MiB, more than the 1.94 MiB
# app partition of partitions-4MiB.csv. partitions-4MiB-nodetree.csv gives the
# app 2.375 MiB and leaves 1.56 MiB for the filesystem.
#
# ESP-IDF reads the partition file name as a literal string, relative to
# ports/esp32 unless absolute, so the absolute path is written to a small
# sdkconfig fragment in the build directory.
set(IDF_TARGET esp32c6)

set(NODETREE_PARTITIONS ${CMAKE_BINARY_DIR}/sdkconfig.nodetree-partitions)
file(WRITE ${NODETREE_PARTITIONS}
    "CONFIG_PARTITION_TABLE_CUSTOM_FILENAME=\"${MICROPY_BOARD_DIR}/partitions-4MiB-nodetree.csv\"\n")

set(SDKCONFIG_DEFAULTS
    boards/sdkconfig.base
    boards/sdkconfig.c6
    boards/sdkconfig.ble
    ${NODETREE_PARTITIONS}
)
