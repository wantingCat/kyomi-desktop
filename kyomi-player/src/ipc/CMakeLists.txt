add_library(
    kyomibridge STATIC
    kyomibridge.cpp
    kyomibridge.h
)
target_compile_features(kyomibridge PRIVATE cxx_std_20)
target_include_directories(kyomibridge PRIVATE ${MEMENTO_INCLUDE_DIRS})
target_compile_options(kyomibridge PRIVATE ${MEMENTO_COMPILER_FLAGS})
target_link_libraries(
    kyomibridge
    PUBLIC dictionary
    PUBLIC Qt6::Core
    PUBLIC Qt6::Network
    PRIVATE Qt6::Gui
    PRIVATE settings
    PRIVATE utils
)
