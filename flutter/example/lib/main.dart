import 'package:flutter/material.dart';
import 'package:kizuna/kizuna.dart';

void main() {
  runApp(const KizunaExampleApp());
}

class KizunaExampleApp extends StatelessWidget {
  const KizunaExampleApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Kizuna — P2P File & Hotspot',
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: Colors.indigo),
        useMaterial3: true,
      ),
      home: const KizunaHomePage(),
    );
  }
}

class KizunaHomePage extends StatefulWidget {
  const KizunaHomePage({super.key});

  @override
  State<KizunaHomePage> createState() => _KizunaHomePageState();
}

class _KizunaHomePageState extends State<KizunaHomePage> with SingleTickerProviderStateMixin {
  late Kizuna _kizuna;
  late TabController _tab;
  bool _initialized = false;
  List<PeerInfo> _peers = [];
  String _status = 'Not initialized';
  PlatformInfo? _platformInfo;
  // Hotspot
  final HotspotApi _hotspot = HotspotApi();
  HotspotStatus? _hotspotStatus;
  bool _hotspotBusy = false;
  final _ssidCtrl = TextEditingController(text: 'Kizuna-Share');
  final _passCtrl = TextEditingController(text: 'kizuna1234');
  String _hotspotMsg = '';

  @override
  void initState() {
    super.initState();
    _tab = TabController(length: 3, vsync: this);
    _initializeKizuna();
    _refreshHotspot();
  }

  Future<void> _initializeKizuna() async {
    try {
      setState(() => _status = 'Initializing...');
      _platformInfo = PlatformInfo.getCurrentPlatform();
      _kizuna = Kizuna();
      final config = KizunaConfig(
        deviceName: 'Flutter Device',
        userName: 'Flutter User',
        enableMdns: true, enableUdp: true, enableBluetooth: false,
        enableEncryption: true, requireAuthentication: true, trustMode: 'manual',
        enableIpv6: true, enableQuic: true, enableWebrtc: true, enableWebsocket: true,
      );
      await _kizuna.initialize(config);
      setState(() { _initialized = true; _status = 'Initialized ✓'; });
    } catch (e) {
      setState(() => _status = 'Init failed: $e');
    }
  }

  Future<void> _discoverPeers() async {
    if (!_initialized) return;
    setState(() => _status = 'Discovering...');
    try {
      final peers = await _kizuna.discoverPeers();
      setState(() { _peers = peers; _status = 'Found ${peers.length} peer(s)'; });
    } catch (e) { setState(() => _status = 'Discovery failed: $e'); }
  }

  Future<void> _refreshHotspot() async {
    try {
      final s = await _hotspot.status();
      setState(() => _hotspotStatus = s);
    } catch (_) {}
  }

  Future<void> _enableHotspot({String? peerId}) async {
    setState(() { _hotspotBusy = true; _hotspotMsg = 'Enabling...'; });
    try {
      final cfg = HotspotConfig(
        ssid: _ssidCtrl.text.trim().isEmpty ? null : _ssidCtrl.text.trim(),
        password: _passCtrl.text.trim().isEmpty ? null : _passCtrl.text.trim(),
        peerId: peerId,
      );
      final status = peerId == null ? await _hotspot.enable(cfg) : await _hotspot.enableRemote(peerId, cfg);
      setState(() { _hotspotStatus = status; _hotspotMsg = 'Enabled via ${status.backend}: ${status.ssid}'; });
    } catch (e) { setState(() => _hotspotMsg = 'Failed: $e'); }
    finally { setState(() => _hotspotBusy = false); }
  }

  Future<void> _disableHotspot() async {
    setState(() { _hotspotBusy = true; _hotspotMsg = 'Disabling...'; });
    try {
      await _hotspot.disable();
      setState(() { _hotspotMsg = 'Disabled'; });
      await _refreshHotspot();
    } catch (e) { setState(() => _hotspotMsg = 'Failed: $e'); }
    finally { setState(() => _hotspotBusy = false); }
  }

  @override
  void dispose() {
    if (_initialized) _kizuna.shutdown();
    _tab.dispose(); _ssidCtrl.dispose(); _passCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('Kizuna — P2P & Hotspot'),
        backgroundColor: Theme.of(context).colorScheme.inversePrimary,
        bottom: TabBar(controller: _tab, tabs: const [
          Tab(icon: Icon(Icons.search), text: 'Discover'),
          Tab(icon: Icon(Icons.folder_shared), text: 'Transfer'),
          Tab(icon: Icon(Icons.wifi_tethering), text: 'Hotspot'),
        ]),
      ),
      body: TabBarView(controller: _tab, children: [
        _buildDiscoverTab(context),
        _buildTransferTab(context),
        _buildHotspotTab(context),
      ]),
    );
  }

  Widget _buildDiscoverTab(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (_platformInfo != null) Card(child: Padding(padding: const EdgeInsets.all(12), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text('Platform: ${_platformInfo!.platform} v${_platformInfo!.version}', style: Theme.of(context).textTheme.titleSmall),
          const SizedBox(height: 4), Text(_status, style: const TextStyle(color: Colors.grey)),
        ]))),
        const SizedBox(height: 12),
        ElevatedButton.icon(onPressed: _initialized ? _discoverPeers : null, icon: const Icon(Icons.refresh), label: const Text('Discover Peers')),
        const SizedBox(height: 12),
        Expanded(child: Card(child: _peers.isEmpty
          ? const Center(child: Text('No peers — run on two devices or enable hotspot'))
          : ListView.builder(itemCount: _peers.length, itemBuilder: (c,i) {
              final p = _peers[i];
              return ListTile(title: Text(p.name), subtitle: Text('ID: ${p.id}\n${p.addresses.join(", ")}'),
                trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                  IconButton(icon: const Icon(Icons.wifi_tethering), tooltip: 'Enable hotspot on peer',
                    onPressed: () => _enableHotspot(peerId: p.id)),
                  IconButton(icon: const Icon(Icons.connect_without_contact), onPressed: () {}),
                ]));
            }))),
      ]),
    );
  }

  Widget _buildTransferTab(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Card(child: Padding(padding: const EdgeInsets.all(16), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text('File Transfer', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 8),
          const Text('Pick a file and send to a discovered peer. Uses Rust core via FFI (flutter_rust_bridge).'),
          const SizedBox(height: 12),
          Row(children: [
            ElevatedButton.icon(onPressed: _peers.isEmpty ? null : () async {
              // In real app: FilePicker + Kizuna().transferFile
              ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('Would send to ${_peers.first.name} via Rust core')));
            }, icon: const Icon(Icons.upload), label: const Text('Pick & Send')),
            const SizedBox(width: 12),
            OutlinedButton.icon(onPressed: () => ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Listening for incoming transfers...'))),
              icon: const Icon(Icons.download), label: const Text('Receive')),
          ]),
        ]))),
        const SizedBox(height: 16),
        Card(child: Padding(padding: const EdgeInsets.all(12), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text('CLI equivalent', style: Theme.of(context).textTheme.labelLarge),
          const SizedBox(height: 4),
          const SelectableText('kizuna send ./photo.jpg --peer <peer-id>\nkizuna receive --output ~/Downloads'),
        ]))),
      ]),
    );
  }

  Widget _buildHotspotTab(BuildContext context) {
    final s = _hotspotStatus;
    final enabled = s?.isEnabled ?? false;
    return Padding(
      padding: const EdgeInsets.all(16),
      child: ListView(children: [
        Card(child: Padding(padding: const EdgeInsets.all(16), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Icon(enabled ? Icons.wifi : Icons.wifi_off, color: enabled ? Colors.green : Colors.grey),
            const SizedBox(width: 8),
            Text('Hotspot: ${s?.state.name ?? "unknown"}', style: Theme.of(context).textTheme.titleMedium),
            const Spacer(),
            if (_hotspotBusy) const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)),
          ]),
          if (s?.ssid != null) ...[
            const SizedBox(height: 8),
            SelectableText('SSID: ${s!.ssid}\nPassword: ${s.password ?? "(open)"}\nBackend: ${s.backend}\nClients: ${s.clients.length}'),
            const SizedBox(height: 8),
            // QR would be: QrImageView(data: 'WIFI:S:${s.ssid};T:WPA;P:${s.password};;')
            Container(padding: const EdgeInsets.all(12), decoration: BoxDecoration(border: Border.all(color: Colors.grey.shade300), borderRadius: BorderRadius.circular(8)),
              child: Column(children: [
                const Icon(Icons.qr_code, size: 96),
                const SizedBox(height: 4),
                SelectableText('WIFI:S:${s.ssid};T:WPA;P:${s.password ?? ""};;', style: const TextStyle(fontFamily: 'monospace', fontSize: 12)),
                const Text('Scan to join', style: TextStyle(fontSize: 12, color: Colors.grey)),
              ])),
          ],
          if (_hotspotMsg.isNotEmpty) Padding(padding: const EdgeInsets.only(top: 8), child: Text(_hotspotMsg, style: TextStyle(color: enabled ? Colors.green : Colors.orange))),
        ]))),
        const SizedBox(height: 12),
        TextField(controller: _ssidCtrl, decoration: const InputDecoration(labelText: 'SSID', hintText: 'Kizuna-Share', border: OutlineInputBorder())),
        const SizedBox(height: 8),
        TextField(controller: _passCtrl, decoration: const InputDecoration(labelText: 'Password (≥8 chars)', hintText: 'kizuna1234', border: OutlineInputBorder()), obscureText: true),
        const SizedBox(height: 12),
        Row(children: [
          Expanded(child: ElevatedButton.icon(
            onPressed: _hotspotBusy ? null : () => _enableHotspot(),
            icon: const Icon(Icons.wifi_tethering), label: const Text('Enable Local Hotspot'),
            style: ElevatedButton.styleFrom(backgroundColor: Colors.green, foregroundColor: Colors.white),
          )),
          const SizedBox(width: 8),
          Expanded(child: OutlinedButton.icon(
            onPressed: _hotspotBusy || !enabled ? null : _disableHotspot,
            icon: const Icon(Icons.wifi_off), label: const Text('Disable'),
          )),
        ]),
        const SizedBox(height: 8),
        OutlinedButton.icon(
          onPressed: _hotspotBusy ? null : _refreshHotspot,
          icon: const Icon(Icons.refresh), label: const Text('Refresh Status'),
        ),
        const Divider(height: 32),
        Card(child: Padding(padding: const EdgeInsets.all(12), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text('Remote Hotspot', style: Theme.of(context).textTheme.titleSmall),
          const SizedBox(height: 4),
          const Text('Enable hotspot on a trusted peer remotely:', style: TextStyle(fontSize: 12, color: Colors.grey)),
          const SizedBox(height: 8),
          if (_peers.isEmpty) const Text('No peers discovered — discover first', style: TextStyle(color: Colors.orange))
          else ..._peers.map((p) => ListTile(
            dense: true,
            title: Text(p.name), subtitle: Text(p.id),
            trailing: ElevatedButton(onPressed: _hotspotBusy ? null : () => _enableHotspot(peerId: p.id), child: const Text('Enable')),
          )),
          const SizedBox(height: 8),
          const SelectableText('CLI: kizuna hotspot enable --ssid MyHotspot --peer <peer-id>\n     kizuna hotspot enable --peer <peer-id> (remote)\n     kizuna hotspot status --json', style: TextStyle(fontFamily: 'monospace', fontSize: 12)),
        ]))),
        const SizedBox(height: 12),
        const Card(child: Padding(padding: EdgeInsets.all(12), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text('Platform Notes', style: TextStyle(fontWeight: FontWeight.bold)),
          SizedBox(height: 4),
          Text('• Android: LocalOnlyHotspot (no root, API 26+)\n• iOS: Opens Settings → Personal Hotspot (Apple restriction)\n• Linux: nmcli, macOS: networksetup, Windows: netsh', style: TextStyle(fontSize: 12, color: Colors.grey)),
        ]))),
      ]),
    );
  }
}
