################################################################################
#
# pi-dv-engine
#
# The Dolby Vision engine of dangerouslaser/libreelec-rpi-dv: a shared
# library, libpi_engine.so.3, that draws with Vulkan. Its shaders come
# compiled (SPIR-V) in the release: GLSLC is left empty so that the host's
# compiler, if there is one, doesn't change the build.
#
################################################################################

PI_DV_ENGINE_VERSION = 0.5.0
PI_DV_ENGINE_SOURCE = pi-dv-engine-$(PI_DV_ENGINE_VERSION).tar.xz
PI_DV_ENGINE_SITE = https://github.com/dangerouslaser/libreelec-rpi-dv/releases/download/engine-$(PI_DV_ENGINE_VERSION)
PI_DV_ENGINE_LICENSE = GPL-2.0+, MIT (parts of the planner)
PI_DV_ENGINE_LICENSE_FILES = \
	LICENSE \
	engine/planner/LICENSES/GPL-2.0.txt \
	engine/planner/LICENSES/MIT-dovi-tool.txt \
	engine/planner/LICENSES/MIT-dovi-tool-cmv40.txt
PI_DV_ENGINE_INSTALL_STAGING = YES
PI_DV_ENGINE_DEPENDENCIES = host-pkgconf ffmpeg vulkan-headers vulkan-loader
PI_DV_ENGINE_CONF_OPTS = \
	-DPI_BUILD_BENCH=OFF \
	-DPI_SHARED=ON \
	-DGLSLC=

$(eval $(cmake-package))
