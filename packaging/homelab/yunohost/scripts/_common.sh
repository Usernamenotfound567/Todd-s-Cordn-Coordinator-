#!/bin/bash

install_cordn() {
    local arch
    arch=$(dpkg --print-architecture)
    install -m 0755 "../bin/cordn-$arch" "$install_dir/cordn-web-admin"
    install -m 0755 ../bin/run.sh "$install_dir/run.sh"
    install -m 0644 ../LICENSE "$install_dir/LICENSE"
    chown "$app:$app" "$data_dir"
    chmod 0700 "$data_dir"
    ynh_config_add_systemd
    ynh_config_add_nginx
    ynh_systemctl --service=nginx --action=reload
    register_cordn
}

register_cordn() {
    yunohost service add "$app" --description="Cordn MLS coordinator"
    ynh_systemctl --service="$app" --action=start
}
