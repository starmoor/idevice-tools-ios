# idevice-tools-ios — iOS/iPadOS device management library (C ABI) & CLI for jailbroken iOS
#
# Defaults to Theos iPhoneOS16.5 SDK. Override via:
#   make SDK=/path/to/iPhoneOS.sdk

SDK       ?= $(HOME)/theos/sdks/iPhoneOS16.5.sdk
IOS_MIN   ?= 14.0
TARGET    ?= aarch64-apple-ios
CARGO     ?= cargo

export SDKROOT := $(SDK)
export CC_aarch64_apple_ios := /usr/bin/clang
export AR_aarch64_apple_ios := /usr/bin/ar
export CFLAGS_aarch64_apple_ios := -arch arm64 -isysroot $(SDK) -miphoneos-version-min=$(IOS_MIN)
export CARGO_TARGET_AARCH64_APPLE_IOS_LINKER := /usr/bin/clang
export CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS := -C link-arg=-arch -C link-arg=arm64 -C link-arg=-isysroot -C link-arg=$(SDK) -C link-arg=-miphoneos-version-min=$(IOS_MIN)

BIN_OUT := target/$(TARGET)/release/idevice-tools
LIB_OUT := target/$(TARGET)/release/libidevicetools.a

.PHONY: all clean deb-rootless deb-roothide deb

all:
	$(CARGO) build --release --target $(TARGET)

deb-rootless:
	./packaging/build-deb.sh rootless

deb-roothide:
	./packaging/build-deb.sh roothide

deb: deb-rootless deb-roothide

clean:
	$(CARGO) clean
	rm -rf build dist
