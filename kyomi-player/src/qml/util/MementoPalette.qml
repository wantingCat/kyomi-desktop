pragma Singleton

import QtQml
import QtQuick

QtObject {
    id: root

    // Kyomi Tokyo Night Design Tokens
    readonly property SystemPalette systemPalette: SystemPalette {
        colorGroup: SystemPalette.Active
    }

    readonly property color base: "#0B0D14"
    readonly property color window: "#12141F"
    readonly property color alternateBase: "#191C2B"
    readonly property color button: "#191C2B"
    readonly property color buttonText: "#EEF0F8"
    readonly property color colorGroup: systemPalette.colorGroup
    readonly property color dark: "#0B0D14"
    readonly property color mid: "#222638"
    readonly property color midlight: "#2A2F45"
    readonly property color light: "#343A54"
    readonly property color border: "#222638"

    readonly property color accent: "#A78BFA"
    readonly property color highlight: "#3B2E68"
    readonly property color highlightedText: "#FFFFFF"

    readonly property color text: "#EEF0F8"
    readonly property color windowText: "#EEF0F8"
    readonly property color placeholderText: "#7E84A3"
    readonly property color shadow: "#05060A"

    readonly property color success: "#34D399"
    readonly property color warning: "#FBBF24"
    readonly property color danger: "#F87171"
}
