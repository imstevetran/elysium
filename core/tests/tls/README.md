A certificate and key for the HTTPS tests only (self-signed, for localhost
and 127.0.0.1). The key is public: never use this pair for a real site.

`mqtt-ca.pem` is a test certificate authority (its key was thrown away),
and `mqtt-broker.pem` with `mqtt-broker-key.pem` is a broker certificate it
signed, for localhost and 127.0.0.1: the MQTT-over-TLS tests trust the CA
through ELYSIUM_CA_FILE, as a home broker set up from Mosquitto's guide is
trusted. The broker's key is public too.
