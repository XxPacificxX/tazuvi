// swift-tools-version:5.9
// Tazuvi Phone: the privacy core of the phone, for Linux phones such as
// those running postmarketOS or Mobian with the Phosh interface.
import PackageDescription

let package = Package(
    name: "TazuviPhone",
    products: [
        .library(name: "TazuviPhoneCore", targets: ["TazuviPhoneCore"]),
        .executable(name: "tazuvi-phone", targets: ["tazuvi-phone"]),
    ],
    targets: [
        .target(name: "TazuviPhoneCore"),
        .executableTarget(name: "tazuvi-phone", dependencies: ["TazuviPhoneCore"]),
        .testTarget(name: "TazuviPhoneCoreTests", dependencies: ["TazuviPhoneCore"]),
    ]
)
