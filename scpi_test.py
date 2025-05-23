import argparse
import serial
import time
import sys

from typing import Optional

def scpi_query(ser, cmd: str, timeout=1):
    ser.reset_input_buffer()
    ser.write((cmd + '\n').encode(encoding='utf-8'))
    time.sleep(timeout)
    return ser.read_all().decode().strip()

def scpi_cmd(ser, cmd: str):
    ser.write((cmd + '\n').encode())

def test_scpi(ser) -> bool:
    tests = []

    def test(cmd: str, expected_response: Optional[str] = None):
        try:
            if expected_response is not None:
                response = scpi_query(ser, cmd)
                if response == expected_response:
                    print(f"[OK] {cmd} → {response}")
                    tests.append((cmd, True))
                else:
                    print(f"[FAIL] {cmd} → Expected: {expected_response}, Actual: {response}")
                    test.append((cmd, False))
            else:
                scpi_cmd(ser, cmd)
                print(f"[OK] {cmd}")
                tests.append((cmd, True))
        except Exception as e:
            print(f"[FAIL] {cmd}: (Exception occurred) {e}")
            tests.append((cmd, False))

    # Run all SCPI command tests
    test("*IDN?", "HTW Dresden,Drehplattform-Treiber,0001,0.1.0")

    test("ROTA:ANGLE?", "0.0")
    test("ROTA:ANGLE 45.0")
    test("ROTA:ANGLE?", "45.0")

    test("ROTATION:ANGLE -10")
    test("rotation:angle?", "-10.0")

    test("ROTATION:POS")

    print("\n=== Summary ===")
    suite_passed = True
    for cmd, success in tests:
        status = "PASS" if success else "FAIL"
        if not success:
            suite_passed = False
        print(f"{cmd:30s} : {status}")
    
    return suite_passed

def main():
    parser = argparse.ArgumentParser(
        description="SCPI Compliance Tester for Rotary Stage Controller"
    )
    parser.add_argument(
        "port", help="Serial port (e.g. COM3 or /dev/ttyUSB0)"
    )
    parser.add_argument(
        "--baudrate", type=int, default=115200, help="Baudrate (default: 115200)"
    )
    parser.add_argument(
        "--timeout", type=float, default=1.0, help="Serial read timeout in seconds"
    )

    args = parser.parse_args()

    try:
        with serial.Serial(
            port=args.port,
            baudrate=args.baudrate,
            bytesize=serial.EIGHTBITS,
            parity=serial.PARITY_NONE,
            stopbits=serial.STOPBITS_ONE,
            timeout=args.timeout
        ) as ser:
            print(f"Connected to {args.port} at {args.baudrate} bps.")
            suite_passed = test_scpi(ser)
            if not suite_passed:
                sys.exit(1)
    except serial.SerialException as e:
        print(f"Could not open serial port {args.port}: {e}")
        sys.exit(1)

if __name__ == "__main__":
    main()
