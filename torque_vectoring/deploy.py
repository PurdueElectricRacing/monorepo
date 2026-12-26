from pathlib import Path
import subprocess

binary = Path(__file__).resolve().parent / "build" / "app"
if not binary.is_file():
    raise SystemExit(f"{binary} is missing. Run build_tv.py first.")

HOST = "root@192.168.50.2"
SERVICE = "/etc/init.d/torque-vectoring"

subprocess.run(["ssh", HOST, f"{SERVICE} stop"], check=True)
subprocess.run(["scp", str(binary), f"{HOST}:/root/app.new"], check=True)
subprocess.run(
    ["ssh", HOST, f"chmod 0755 /root/app.new && mv /root/app.new /root/app && {SERVICE} start"],
    check=True,
)
