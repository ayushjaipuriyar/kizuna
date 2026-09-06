//
//  Generated file. Do not edit.
//

// clang-format off

#include "generated_plugin_registrant.h"

#include <kizuna/kizuna_plugin.h>

void fl_register_plugins(FlPluginRegistry* registry) {
  g_autoptr(FlPluginRegistrar) kizuna_registrar =
      fl_plugin_registry_get_registrar_for_plugin(registry, "KizunaPlugin");
  kizuna_plugin_register_with_registrar(kizuna_registrar);
}
